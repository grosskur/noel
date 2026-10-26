# Storage sync worker: bucket, queue and service.
terraform {
  required_version = ">= 1.6"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.40"
    }
  }

  backend "s3" {
    bucket = "example-terraform-state"
    key    = "storage/sync-worker.tfstate"
    region = "us-east-1"
  }
}

provider "aws" {
  region = var.region

  default_tags {
    tags = local.common_tags
  }
}

variable "region" {
  type        = string
  description = "AWS region to deploy into."
  default     = "us-east-1"
}

variable "replicas" {
  type    = number
  default = 3

  validation {
    condition     = var.replicas > 0 && var.replicas <= 10
    error_message = "Replicas must be between 1 and 10."
  }
}

variable "enable_tracing" {
  type    = bool
  default = false
}

locals {
  name = "sync-worker"
  common_tags = {
    Service     = local.name
    Environment = terraform.workspace
    ManagedBy   = "terraform"
  }
  queue_names = [for i in range(var.replicas) : "${local.name}-${i}"]
}

data "aws_caller_identity" "current" {}

data "aws_iam_policy_document" "worker" {
  statement {
    sid     = "ReadBucket"
    actions = ["s3:GetObject", "s3:ListBucket"]
    resources = [
      aws_s3_bucket.archive.arn,
      "${aws_s3_bucket.archive.arn}/*",
    ]
  }

  statement {
    actions   = ["sqs:ReceiveMessage", "sqs:DeleteMessage"]
    resources = [for q in aws_sqs_queue.work : q.arn]
  }
}

resource "aws_s3_bucket" "archive" {
  bucket        = "${local.name}-archive-${data.aws_caller_identity.current.account_id}"
  force_destroy = false

  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_s3_bucket_versioning" "archive" {
  bucket = aws_s3_bucket.archive.id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_sqs_queue" "work" {
  count                      = var.replicas
  name                       = local.queue_names[count.index]
  visibility_timeout_seconds = 300
  message_retention_seconds  = 86400
  tags = merge(local.common_tags, {
    Index = tostring(count.index)
  })
}

resource "aws_iam_role" "worker" {
  name = "${local.name}-role"
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Action    = "sts:AssumeRole"
      Principal = { Service = "ecs-tasks.amazonaws.com" }
    }]
  })
}

resource "aws_iam_role_policy" "worker" {
  role   = aws_iam_role.worker.id
  policy = data.aws_iam_policy_document.worker.json
}

module "service" {
  source = "./modules/ecs-service"

  name          = local.name
  replicas      = var.replicas
  role_arn      = aws_iam_role.worker.arn
  tracing       = var.enable_tracing ? "enabled" : "disabled"
  extra_env     = { LOG_LEVEL = "info", MAX_ATTEMPTS = 5 }
  health_checks = null

  depends_on = [aws_iam_role_policy.worker]
}

output "bucket_name" {
  value       = aws_s3_bucket.archive.bucket
  description = "Name of the archive bucket."
}

output "queue_urls" {
  value = [for q in aws_sqs_queue.work : q.url]
}

output "startup_script" {
  sensitive = true
  value     = <<-EOT
    #!/bin/sh
    export REGION=${var.region}
    exec /usr/local/bin/sync-worker --replicas=${var.replicas}
  EOT
}
