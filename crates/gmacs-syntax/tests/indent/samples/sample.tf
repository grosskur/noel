# A sample for generic nesting in Terraform, in the style of
# `terraform fmt`.

terraform {
  required_version = ">= 1.5"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.0"
    }
  }
}

variable "names" {
  type    = list(string)
  default = ["a", "b"]
}

locals {
  tags = merge(
    var.common_tags,
    {
      Name = "sample"
    },
  )
  enabled = var.count > 0 &&
    var.region != ""
  zones = [
    "us-east-1a",
    "us-east-1b",
  ]
}

resource "aws_instance" "web" {
  count         = length(var.names)
  ami           = "ami-123456"
  instance_type = "t3.micro"

  user_data = <<-EOT
    #!/bin/bash
    echo hello
  EOT

  dynamic "ebs_block_device" {
    for_each = var.volumes
    content {
      device_name = ebs_block_device.value.name
    }
  }

  lifecycle {
    ignore_changes = [tags]
  }
}
