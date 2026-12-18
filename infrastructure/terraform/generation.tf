# Durable serverless generation pipeline (Phase 3):
# - `atlas_worker` Lambda (VPC, 10240 MB, 900s) with S3 access to both `assets/*` and `generation/*`.
# - Standard Step Functions state machine `vellum-and-vector-pipeline-generation` looping
#   stage-group invocations until `done == true` or canceled, with retry + failure recording.
# - Grants `atlas_api` permission to start, describe, and stop executions on this state machine.

data "aws_iam_policy_document" "worker_assume" {
  statement {
    effect = "Allow"
    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }
    actions = ["sts:AssumeRole"]
  }
}

resource "aws_iam_role" "worker" {
  name               = "${local.prefix}-worker"
  assume_role_policy = data.aws_iam_policy_document.worker_assume.json
}

resource "aws_iam_role_policy_attachment" "worker_basic" {
  role       = aws_iam_role.worker.name
  policy_arn = "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole"
}

resource "aws_iam_role_policy_attachment" "worker_vpc" {
  role       = aws_iam_role.worker.name
  policy_arn = "arn:aws:iam::aws:policy/service-role/AWSLambdaVPCAccessExecutionRole"
}

# Only the generation worker accesses private ADR 0026 generation packs (`generation/*`)
# in addition to publishing GIS rasters/vectors under `assets/*`.
data "aws_iam_policy_document" "worker_storage" {
  statement {
    actions = ["s3:GetObject", "s3:PutObject", "s3:DeleteObject"]
    resources = [
      "${aws_s3_bucket.storage.arn}/${local.assets_prefix}/*",
      "${aws_s3_bucket.storage.arn}/${local.generation_prefix}/*",
    ]
  }
  statement {
    actions   = ["s3:ListBucket"]
    resources = [aws_s3_bucket.storage.arn]
    condition {
      test     = "StringLike"
      variable = "s3:prefix"
      values = [
        "${local.assets_prefix}/*",
        "${local.generation_prefix}/*",
      ]
    }
  }
}

resource "aws_iam_role_policy" "worker_storage" {
  name   = "${local.prefix}-worker-storage"
  role   = aws_iam_role.worker.id
  policy = data.aws_iam_policy_document.worker_storage.json
}

module "worker_lambda" {
  source            = "git::https://github.com/chris-arsenault/ahara-tf-patterns.git//modules/lambda?ref=34287b1925e1b5681281c1fb3ee9199211202ec9"
  name              = "${local.prefix}-worker"
  layers            = [aws_lambda_layer_version.science.arn]
  package_file      = "${path.module}/../../target/lambda/atlas_worker.zip"
  runtime           = "python3.12"
  handler           = "atlas.generation.worker.handler"
  role_arn          = aws_iam_role.worker.arn
  vpc               = module.ctx.vpc
  timeout           = 900
  memory_size       = 10240
  ephemeral_storage = 2048

  environment = {
    DB_HOST           = module.ctx.rds.address
    DB_PORT           = tostring(module.ctx.rds.port)
    DB_NAME           = nonsensitive(data.aws_ssm_parameter.app_db_database.value)
    DB_USERNAME       = nonsensitive(data.aws_ssm_parameter.app_db_username.value)
    DB_PASSWORD       = data.aws_ssm_parameter.app_db_password.value
    STORAGE_BUCKET    = aws_s3_bucket.storage.id
    ASSETS_PREFIX     = local.assets_prefix
    GENERATION_PREFIX = local.generation_prefix
    RUST_LOG          = "info"
  }

  depends_on = [aws_iam_role_policy.worker_storage, aws_iam_role_policy_attachment.worker_vpc]
}

# Step Functions Standard state machine and role (names match `pipeline` deployer policy).
data "aws_iam_policy_document" "pipeline_assume" {
  statement {
    effect = "Allow"
    principals {
      type        = "Service"
      identifiers = ["states.amazonaws.com"]
    }
    actions = ["sts:AssumeRole"]
  }
}

resource "aws_iam_role" "generation_pipeline" {
  name               = "${local.prefix}-pipeline-generation"
  assume_role_policy = data.aws_iam_policy_document.pipeline_assume.json
}

data "aws_iam_policy_document" "generation_pipeline" {
  statement {
    actions   = ["lambda:InvokeFunction"]
    resources = [module.worker_lambda.function_arn]
  }
}

resource "aws_iam_role_policy" "generation_pipeline" {
  name   = "${local.prefix}-pipeline-generation"
  role   = aws_iam_role.generation_pipeline.id
  policy = data.aws_iam_policy_document.generation_pipeline.json
}

resource "aws_sfn_state_machine" "generation" {
  name     = "${local.prefix}-pipeline-generation"
  type     = "STANDARD"
  role_arn = aws_iam_role.generation_pipeline.arn

  definition = jsonencode({
    Comment = "Runs Vellum & Vector generation stage groups sequentially with PostGIS resume boundaries."
    StartAt = "Initialize"
    States = {
      Initialize = {
        Type = "Pass"
        Parameters = {
          "jobId.$"         = "$.jobId"
          publishedRevision = null
        }
        Next = "RunStage"
      }
      RunStage = {
        Type     = "Task"
        Resource = module.worker_lambda.function_arn
        Parameters = {
          "jobId.$"             = "$.jobId"
          "publishedRevision.$" = "$.publishedRevision"
        }
        Retry = [
          {
            ErrorEquals     = ["Lambda.ServiceException", "Lambda.AWSLambdaException", "Lambda.SdkClientException", "Lambda.TooManyRequestsException"]
            IntervalSeconds = 2
            MaxAttempts     = 3
            BackoffRate     = 2.0
          },
          {
            ErrorEquals     = ["States.TaskFailed"]
            IntervalSeconds = 5
            MaxAttempts     = 2
            BackoffRate     = 2.0
          }
        ]
        Catch = [
          {
            ErrorEquals = ["States.ALL"]
            ResultPath  = "$.error"
            Next        = "MarkFailed"
          }
        ]
        Next = "CheckDone"
      }
      CheckDone = {
        Type = "Choice"
        Choices = [
          {
            Variable      = "$.done"
            BooleanEquals = true
            Next          = "Done"
          }
        ]
        Default = "RunStage"
      }
      MarkFailed = {
        Type     = "Task"
        Resource = module.worker_lambda.function_arn
        Parameters = {
          "jobId.$"             = "$.jobId"
          "publishedRevision.$" = "$.publishedRevision"
          "markFailed"          = true
          "error.$"             = "$.error.Cause"
        }
        Next = "CheckDone"
      }
      Done = {
        Type = "Succeed"
      }
    }
  })

  depends_on = [aws_iam_role_policy.generation_pipeline]
}

# Allow atlas_api to start, inspect, and cancel generation state machine executions.
data "aws_iam_policy_document" "api_generation_sfn" {
  statement {
    actions   = ["states:StartExecution"]
    resources = [aws_sfn_state_machine.generation.arn]
  }
  statement {
    actions   = ["states:StopExecution", "states:DescribeExecution"]
    resources = ["arn:aws:states:us-east-1:${data.aws_caller_identity.current.account_id}:execution:${aws_sfn_state_machine.generation.name}:*"]
  }
}

resource "aws_iam_role_policy" "api_generation_sfn" {
  name   = "${local.prefix}-api-generation-sfn"
  role   = aws_iam_role.api.id
  policy = data.aws_iam_policy_document.api_generation_sfn.json
}

output "worker_function_name" { value = module.worker_lambda.function_name }
output "generation_state_machine_arn" { value = aws_sfn_state_machine.generation.arn }
