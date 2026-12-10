# Cognito clients for Vellum & Vector on the shared Ahara user pool (INTEGRATION.md Step 6).

module "cognito_app" {
  source              = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/cognito-app?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  name                = "${local.prefix}-app"
  cognito             = module.ctx.cognito
  public_oauth_client = true
  callback_urls       = ["https://${local.app}/"]
  logout_urls         = ["https://${local.app}/"]
}

# Confidential OAuth client for Claude.ai and ChatGPT MCP connectors.
module "cognito_mcp" {
  source = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/cognito-app?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  name   = "${local.prefix}-mcp"
  callback_urls = [
    "https://claude.ai/api/mcp/auth_callback",
    "https://chatgpt.com/connector/oauth/30_hK2TSUdMs",
  ]
  cognito = module.ctx.cognito
}

output "cognito_app_client_id" { value = module.cognito_app.client_id }
output "cognito_mcp_client_id" { value = module.cognito_mcp.client_id }
