terraform {
  required_version = ">= 1.14"
  required_providers {
    aws    = { source = "hashicorp/aws", version = "~> 6.22" }
    random = { source = "hashicorp/random", version = "~> 3.7" }
  }
  backend "s3" {
    region       = "us-east-1"
    key          = "projects/vellum-and-vector.tfstate"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "us-east-1"
  default_tags {
    tags = { Project = "vellum-and-vector", ManagedBy = "Terraform" }
  }
}

locals {
  prefix = "vellum-and-vector"
  app    = "maps.ahara.io"
}

module "ctx" {
  source = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/platform-context?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
}

module "frontend" {
  source                     = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/website?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  prefix                     = local.prefix
  hostname                   = local.app
  response_headers_policy_id = aws_cloudfront_response_headers_policy.browser_runtime.id
  site_directory             = "${path.module}/../../frontend/dist"
  encrypt                    = false
  runtime_config = {
    apiBaseUrl        = "https://${local.api_hostname}"
    cognitoDomain     = module.ctx.cognito.domain
    cognitoUserPoolId = module.ctx.cognito.user_pool_id
    cognitoClientId   = module.cognito_app.client_id
    mcpUrl            = "https://${local.api_hostname}/mcp"
  }
}

resource "aws_cloudfront_response_headers_policy" "browser_runtime" {
  name = "${local.prefix}-browser-runtime"
  custom_headers_config {
    items {
      header   = "Cross-Origin-Opener-Policy"
      value    = "same-origin"
      override = true
    }
    items {
      header   = "Cross-Origin-Embedder-Policy"
      value    = "require-corp"
      override = true
    }
  }
}

output "app_url" { value = "https://${local.app}" }
output "bucket_name" { value = module.frontend.bucket_name }
output "distribution_id" { value = module.frontend.distribution_id }

resource "aws_lambda_layer_version" "science" {
  layer_name          = "${local.prefix}-science"
  filename            = "${path.module}/../../target/lambda/atlas_science.zip"
  source_code_hash    = filebase64sha256("${path.module}/../../target/lambda/atlas_science.zip")
  compatible_runtimes = ["python3.12"]

  lifecycle {
    create_before_destroy = true
  }
}
