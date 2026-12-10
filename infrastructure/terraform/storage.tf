# Private S3 storage for published GIS assets (`assets/`) and private V2 generation packs
# (`generation/`, ADR 0026). API and worker IAM policies scope each prefix separately.

data "aws_caller_identity" "current" {}

locals {
  storage_bucket_name = "${local.prefix}-storage-${data.aws_caller_identity.current.account_id}"
  assets_prefix       = "assets"
  generation_prefix   = "generation"
}

resource "aws_s3_bucket" "storage" {
  bucket = local.storage_bucket_name
}

resource "aws_s3_bucket_public_access_block" "storage" {
  bucket                  = aws_s3_bucket.storage.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_server_side_encryption_configuration" "storage" {
  bucket = aws_s3_bucket.storage.id
  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

# Browsers read published GeoTIFF and GeoJSON assets directly via authorized presigned range reads.
resource "aws_s3_bucket_cors_configuration" "storage" {
  bucket = aws_s3_bucket.storage.id

  cors_rule {
    allowed_origins = ["https://${local.app}"]
    allowed_methods = ["GET", "HEAD"]
    allowed_headers = ["Range", "If-None-Match", "If-Modified-Since"]
    expose_headers  = ["Accept-Ranges", "Content-Length", "Content-Range", "ETag"]
    max_age_seconds = 3000
  }
}

resource "aws_s3_bucket_lifecycle_configuration" "storage" {
  bucket = aws_s3_bucket.storage.id

  rule {
    id     = "abort-incomplete-multipart"
    status = "Enabled"
    filter {}
    abort_incomplete_multipart_upload {
      days_after_initiation = 7
    }
  }
}

output "storage_bucket_name" { value = aws_s3_bucket.storage.id }
output "storage_bucket_arn" { value = aws_s3_bucket.storage.arn }
