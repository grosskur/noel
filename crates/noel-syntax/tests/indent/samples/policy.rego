package authz

default allow := false

allow if {
	input.method == "GET"
	input.role in ["admin", "editor"]
}

test_allow_admin if {
	allow
		with input as {
			"method": "GET",
			"role": "admin",
		}
}
