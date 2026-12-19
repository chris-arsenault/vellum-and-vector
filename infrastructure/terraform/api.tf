# Hosted Python GIS & authoring API Lambda (`atlas_api`) behind the shared Ahara ALB.
# Uses Cognito JWT validation on ALB listener priority 431 (health check at 430,
# MCP at 429, protected resource metadata at 428). CloudFront (module.edge)
# fronts the hostname.

locals {
  site_origin  = "https://${local.app}"
  api_hostname = "api.${local.app}"
}

data "aws_ssm_parameter" "app_db_username" {
  name = "/ahara/db/${local.prefix}/username"
}

data "aws_ssm_parameter" "app_db_password" {
  name = "/ahara/db/${local.prefix}/password"
}

data "aws_ssm_parameter" "app_db_database" {
  name = "/ahara/db/${local.prefix}/database"
}

data "aws_ssm_parameter" "agent_issuer" {
  name = "/ahara-auth/agent-issuer"
}

# Ahara API keys: the edge swaps them for JWTs from this issuer, bound to the
# API base URL registered in the ahara-auth app registry.
data "aws_ssm_parameter" "key_issuer" {
  name = "/ahara-auth/key-issuer"
}

data "aws_ssm_parameter" "key_jwks" {
  name = "/ahara-auth/key-jwks"
}

data "aws_iam_policy_document" "api_assume" {
  statement {
    effect = "Allow"
    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }
    actions = ["sts:AssumeRole"]
  }
}

resource "aws_iam_role" "api" {
  name               = "${local.prefix}-api"
  assume_role_policy = data.aws_iam_policy_document.api_assume.json
}

resource "aws_iam_role_policy_attachment" "api_basic" {
  role       = aws_iam_role.api.name
  policy_arn = "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole"
}

resource "aws_iam_role_policy_attachment" "api_vpc" {
  role       = aws_iam_role.api.name
  policy_arn = "arn:aws:iam::aws:policy/service-role/AWSLambdaVPCAccessExecutionRole"
}

# Scoped strictly to published GIS assets (`assets/*`); private generation packs (`generation/*`)
# remain inaccessible to the interactive HTTP API Lambda.
data "aws_iam_policy_document" "api_assets" {
  statement {
    actions   = ["s3:GetObject", "s3:PutObject", "s3:DeleteObject"]
    resources = ["${aws_s3_bucket.storage.arn}/${local.assets_prefix}/*"]
  }
  statement {
    actions   = ["s3:ListBucket"]
    resources = [aws_s3_bucket.storage.arn]
    condition {
      test     = "StringLike"
      variable = "s3:prefix"
      values   = ["${local.assets_prefix}/*"]
    }
  }
}

resource "aws_iam_role_policy" "api_assets" {
  name   = "${local.prefix}-api-assets"
  role   = aws_iam_role.api.id
  policy = data.aws_iam_policy_document.api_assets.json
}

module "api_lambda" {
  source       = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/lambda?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  name         = "${local.prefix}-api"
  layers       = [aws_lambda_layer_version.science.arn]
  package_file = "${path.module}/../../target/lambda/atlas_api.zip"
  runtime      = "python3.12"
  handler      = "atlas.hosts.hosted.handler"
  role_arn     = aws_iam_role.api.arn
  vpc          = module.ctx.vpc
  timeout      = 30
  memory_size  = 1024

  environment = {
    DB_HOST                      = module.ctx.rds.address
    DB_PORT                      = tostring(module.ctx.rds.port)
    DB_NAME                      = nonsensitive(data.aws_ssm_parameter.app_db_database.value)
    DB_USERNAME                  = nonsensitive(data.aws_ssm_parameter.app_db_username.value)
    DB_PASSWORD                  = data.aws_ssm_parameter.app_db_password.value
    STORAGE_BUCKET               = aws_s3_bucket.storage.id
    ASSETS_PREFIX                = local.assets_prefix
    SITE_ORIGIN                  = local.site_origin
    API_BASE_URL                 = "https://${local.api_hostname}"
    COGNITO_DOMAIN               = module.ctx.cognito.domain
    JWT_ISSUER                   = module.ctx.cognito.issuer
    KEY_ISSUER                   = nonsensitive(data.aws_ssm_parameter.key_issuer.value)
    ALLOWED_CLIENT_IDS           = local.web_client_id
    GENERATION_STATE_MACHINE_ARN = aws_sfn_state_machine.generation.arn
  }

  depends_on = [aws_iam_role_policy.api_assets, aws_iam_role_policy_attachment.api_vpc]
}

resource "aws_lb_target_group" "api" {
  name        = "${local.prefix}-api-tg"
  target_type = "lambda"
}

resource "aws_lambda_permission" "api_alb" {
  statement_id  = "AllowALBInvoke"
  action        = "lambda:InvokeFunction"
  function_name = module.api_lambda.function_name
  principal     = "elasticloadbalancing.amazonaws.com"
  source_arn    = aws_lb_target_group.api.arn
}

resource "aws_lb_target_group_attachment" "api" {
  target_group_arn = aws_lb_target_group.api.arn
  target_id        = module.api_lambda.function_arn
  depends_on       = [aws_lambda_permission.api_alb]
}

# Listener priorities 430-439 reserved for vellum-and-vector on the shared ALB.
resource "aws_lb_listener_rule" "api_health" {
  listener_arn = module.ctx.alb.listener_arn
  priority     = 430

  condition {
    host_header {
      values = [local.api_hostname]
    }
  }
  condition {
    path_pattern {
      values = ["/health"]
    }
  }
  condition {
    http_request_method {
      values = ["GET", "HEAD"]
    }
  }

  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.api.arn
  }
}

# RFC 9728 metadata naming ahara-auth's shared OAuth discovery endpoint and
# the full MCP URL. Chat agents read it after a 401 from /mcp (the edge adds
# the challenge).
resource "aws_lb_listener_rule" "api_protected_resource" {
  listener_arn = module.ctx.alb.listener_arn
  priority     = 428

  condition {
    host_header {
      values = [local.api_hostname]
    }
  }
  condition {
    path_pattern {
      values = ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/mcp"]
    }
  }

  action {
    type = "fixed-response"

    fixed_response {
      content_type = "application/json"
      status_code  = "200"
      message_body = jsonencode({
        resource                 = "https://${local.api_hostname}/mcp"
        authorization_servers    = [nonsensitive(data.aws_ssm_parameter.agent_issuer.value)]
        bearer_methods_supported = ["header"]
        scopes_supported         = ["openid", "profile", "email"]
      })
    }
  }
}

# Chat agents sign in through the shared pool by CIMD (no Vellum MCP client):
# the token must be for this API and the account must have the app.
resource "aws_lb_listener_rule" "api_mcp" {
  listener_arn = module.ctx.alb.listener_arn
  priority     = 429

  condition {
    host_header {
      values = [local.api_hostname]
    }
  }
  condition {
    path_pattern {
      values = ["/mcp"]
    }
  }

  action {
    type = "jwt-validation"

    jwt_validation {
      issuer        = module.ctx.cognito.issuer
      jwks_endpoint = module.ctx.cognito.jwks

      additional_claim {
        name   = "aud"
        format = "single-string"
        values = ["https://${local.api_hostname}/mcp"]
      }
      additional_claim {
        name   = "ahara_apps"
        format = "string-array"
        values = ["vellum-and-vector"]
      }
      additional_claim {
        name   = "token_use"
        format = "single-string"
        values = ["access"]
      }
    }
  }

  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.api.arn
  }
}

# API key rules. The edge swaps an Ahara API key for a key-issuer JWT and adds
# X-Ahara-Auth: key (stripping any client-sent copy), which selects these rules
# ahead of the Cognito ones for the same paths.
locals {
  api_key_rules = {
    mcp = { priority = 426, paths = ["/mcp"] }
    all = { priority = 427, paths = ["/*"] }
  }
}

resource "aws_lb_listener_rule" "api_key" {
  for_each     = local.api_key_rules
  listener_arn = module.ctx.alb.listener_arn
  priority     = each.value.priority

  condition {
    host_header {
      values = [local.api_hostname]
    }
  }
  condition {
    path_pattern {
      values = each.value.paths
    }
  }
  condition {
    http_header {
      http_header_name = "X-Ahara-Auth"
      values           = ["key"]
    }
  }

  action {
    type = "jwt-validation"

    jwt_validation {
      issuer        = nonsensitive(data.aws_ssm_parameter.key_issuer.value)
      jwks_endpoint = nonsensitive(data.aws_ssm_parameter.key_jwks.value)

      additional_claim {
        name   = "aud"
        format = "single-string"
        values = ["https://${local.api_hostname}"]
      }
      additional_claim {
        name   = "token_use"
        format = "single-string"
        values = ["access"]
      }
    }
  }

  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.api.arn
  }
}

resource "aws_lb_listener_rule" "api_authenticated" {
  listener_arn = module.ctx.alb.listener_arn
  priority     = 431

  condition {
    host_header {
      values = [local.api_hostname]
    }
  }
  condition {
    path_pattern {
      values = ["/*"]
    }
  }

  action {
    type = "jwt-validation"

    jwt_validation {
      issuer        = module.ctx.cognito.issuer
      jwks_endpoint = module.ctx.cognito.jwks

      additional_claim {
        name   = "client_id"
        format = "single-string"
        values = [local.web_client_id]
      }
      additional_claim {
        name   = "ahara_apps"
        format = "string-array"
        values = ["vellum-and-vector"]
      }
      additional_claim {
        name   = "token_use"
        format = "single-string"
        values = ["access"]
      }
    }
  }

  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.api.arn
  }
}

resource "aws_acm_certificate" "api" {
  domain_name       = local.api_hostname
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

resource "aws_route53_record" "api_cert_validation" {
  for_each = {
    for dvo in aws_acm_certificate.api.domain_validation_options :
    dvo.domain_name => {
      name  = dvo.resource_record_name
      type  = dvo.resource_record_type
      value = dvo.resource_record_value
    }
  }

  zone_id         = module.ctx.route53_zone_id
  name            = each.value.name
  type            = each.value.type
  ttl             = 60
  records         = [each.value.value]
  allow_overwrite = true
}

resource "aws_acm_certificate_validation" "api" {
  certificate_arn         = aws_acm_certificate.api.arn
  validation_record_fqdns = [for r in aws_route53_record.api_cert_validation : r.fqdn]
}

resource "aws_lb_listener_certificate" "api" {
  listener_arn    = module.ctx.alb.listener_arn
  certificate_arn = aws_acm_certificate_validation.api.certificate_arn
}

# CloudFront in front of the API: adds the WWW-Authenticate challenge to the
# ALB's 401s so chat agents find the sign-in metadata, and swaps Ahara API
# keys for tokens.
module "edge" {
  source = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/edge"

  hostname        = local.api_hostname
  certificate_arn = aws_acm_certificate_validation.api.certificate_arn
  alb             = module.ctx.alb
}

# The API's A record pointed at the ALB. Moving it into the edge module
# updates it in place to CloudFront, so the hostname never goes away.
moved {
  from = aws_route53_record.api_dns
  to   = module.edge.aws_route53_record.this["A"]
}

output "api_function_name" { value = module.api_lambda.function_name }
output "api_url" { value = "https://${local.api_hostname}" }
