# Shared Ahara public PKCE web client (published by ahara-auth).
data "aws_ssm_parameter" "web_client_id" {
  name = "/ahara-auth/web-client-id"
}

locals {
  web_client_id = nonsensitive(data.aws_ssm_parameter.web_client_id.value)
}

output "cognito_app_client_id" { value = local.web_client_id }
