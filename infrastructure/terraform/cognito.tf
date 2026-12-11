# Cognito clients for Vellum & Vector on the shared Ahara user pool (INTEGRATION.md Step 6).

module "cognito_app" {
  source              = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/cognito-app?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  name                = "${local.prefix}-app"
  cognito             = module.ctx.cognito
  public_oauth_client = true
  callback_urls       = ["https://${local.app}/"]
  logout_urls         = ["https://${local.app}/"]
}

output "cognito_app_client_id" { value = module.cognito_app.client_id }
