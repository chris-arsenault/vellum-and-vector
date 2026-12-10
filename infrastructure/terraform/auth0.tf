# Vellum & Vector in the shared Ahara Auth0 tenant (ahara/INTEGRATION.md, Step 6b).
# Ahara-infra owns the tenant, shared accounts connection, and auth.ahara.io; this file owns
# Vellum & Vector's first-party application and API resource server.

data "aws_ssm_parameter" "auth0_domain" {
  name = "/ahara/auth0/domain"
}

data "aws_ssm_parameter" "auth0_client_id" {
  name = "/ahara/auth0/client-id"
}

data "aws_ssm_parameter" "auth0_client_secret" {
  name = "/ahara/auth0/client-secret"
}

data "aws_ssm_parameter" "auth0_issuer" {
  name = "/ahara/auth0/issuer"
}

data "aws_ssm_parameter" "auth0_connection_id" {
  name = "/ahara/auth0/connection-id"
}

data "aws_ssm_parameter" "auth0_connection_name" {
  name = "/ahara/auth0/connection-name"
}

provider "auth0" {
  domain        = nonsensitive(data.aws_ssm_parameter.auth0_domain.value)
  client_id     = nonsensitive(data.aws_ssm_parameter.auth0_client_id.value)
  client_secret = data.aws_ssm_parameter.auth0_client_secret.value
}

locals {
  auth0_issuer          = nonsensitive(data.aws_ssm_parameter.auth0_issuer.value)
  auth0_sign_in         = trimsuffix(local.auth0_issuer, "/")
  auth0_connection_id   = nonsensitive(data.aws_ssm_parameter.auth0_connection_id.value)
  auth0_connection_name = nonsensitive(data.aws_ssm_parameter.auth0_connection_name.value)
  site_origin           = "https://${local.app}"
  api_hostname          = "api.${local.app}"
  api_audience          = "https://${local.api_hostname}"
}

resource "auth0_client" "web" {
  name                = "Vellum & Vector"
  description         = "The Vellum & Vector world atlas."
  app_type            = "native"
  is_first_party      = true
  oidc_conformant     = true
  grant_types         = ["authorization_code", "refresh_token", "urn:ietf:params:oauth:grant-type:device_code"]
  callbacks           = ["${local.site_origin}/"]
  allowed_logout_urls = ["${local.site_origin}/"]
  web_origins         = [local.site_origin]
  allowed_origins     = [local.site_origin]

  jwt_configuration {
    alg = "RS256"
  }

  refresh_token {
    expiration_type = "expiring"
    rotation_type   = "rotating"
  }
}

resource "auth0_client_credentials" "web" {
  client_id             = auth0_client.web.client_id
  authentication_method = "none"
}

resource "auth0_connection_client" "web" {
  connection_id = local.auth0_connection_id
  client_id     = auth0_client.web.client_id
}

resource "auth0_resource_server" "api" {
  identifier           = local.api_audience
  name                 = "Vellum & Vector API"
  signing_alg          = "RS256"
  allow_offline_access = true

  skip_consent_for_verifiable_first_party_clients = true
  subject_type_authorization {
    user {
      policy = "require_client_grant"
    }
    client {
      policy = "deny_all"
    }
  }
}

resource "auth0_client_grant" "web_api" {
  client_id    = auth0_client.web.client_id
  audience     = auth0_resource_server.api.identifier
  scopes       = []
  subject_type = "user"
}

output "auth0_web_client_id" { value = auth0_client.web.client_id }
output "api_url" { value = local.api_audience }
