# DevSpace's team locks (docs/adr/0014-team-locks-in-s3.md): one private bucket, and an IAM
# user per teammate that can read and write lock objects under the prefix and
# nothing else. No access keys are made here, so the state holds no secrets.

resource "aws_s3_bucket" "locks" {
  bucket = var.bucket_name
}

resource "aws_s3_bucket_public_access_block" "locks" {
  bucket = aws_s3_bucket.locks.id

  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_ownership_controls" "locks" {
  bucket = aws_s3_bucket.locks.id

  rule {
    object_ownership = "BucketOwnerEnforced"
  }
}

resource "aws_s3_bucket_server_side_encryption_configuration" "locks" {
  bucket = aws_s3_bucket.locks.id

  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

# Versioning stays off: a lock is overwritten in place, and conditional
# writes (If-None-Match, If-Match) are what make it safe.

resource "aws_s3_bucket_lifecycle_configuration" "locks" {
  bucket = aws_s3_bucket.locks.id

  rule {
    id     = "expire-old-locks"
    status = "Enabled"

    filter {
      prefix = var.prefix
    }

    expiration {
      days = var.expire_after_days
    }
  }
}

# Refuse anything that isn't over TLS.
data "aws_iam_policy_document" "bucket" {
  statement {
    sid     = "DenyInsecureTransport"
    effect  = "Deny"
    actions = ["s3:*"]
    resources = [
      aws_s3_bucket.locks.arn,
      "${aws_s3_bucket.locks.arn}/*",
    ]

    principals {
      type        = "*"
      identifiers = ["*"]
    }

    condition {
      test     = "Bool"
      variable = "aws:SecureTransport"
      values   = ["false"]
    }
  }
}

resource "aws_s3_bucket_policy" "locks" {
  bucket = aws_s3_bucket.locks.id
  policy = data.aws_iam_policy_document.bucket.json

  depends_on = [aws_s3_bucket_public_access_block.locks]
}

# What every teammate's key may do: read and write lock objects, and list
# the prefix. Without ListBucket, S3 answers a lock that doesn't exist with
# 403 instead of 404, and DevSpace can't tell "free" from "not allowed".
data "aws_iam_policy_document" "teammate" {
  statement {
    sid       = "LockObjects"
    actions   = ["s3:GetObject", "s3:PutObject"]
    resources = ["${aws_s3_bucket.locks.arn}/${var.prefix}*"]
  }

  statement {
    sid       = "ListLockPrefix"
    actions   = ["s3:ListBucket"]
    resources = [aws_s3_bucket.locks.arn]

    condition {
      test     = "StringLike"
      variable = "s3:prefix"
      values   = ["${var.prefix}*"]
    }
  }
}

resource "aws_iam_group" "team" {
  name = "devspace-team-locks"
}

resource "aws_iam_group_policy" "team" {
  name   = "devspace-team-locks"
  group  = aws_iam_group.team.name
  policy = data.aws_iam_policy_document.teammate.json
}

resource "aws_iam_user" "teammate" {
  for_each = var.teammates

  name = "devspace-lock-${each.key}"
}

resource "aws_iam_user_group_membership" "teammate" {
  for_each = var.teammates

  user   = aws_iam_user.teammate[each.key].name
  groups = [aws_iam_group.team.name]
}
