output "bucket" {
  description = "Bucket name for Settings › Team."
  value       = aws_s3_bucket.locks.bucket
}

output "region" {
  description = "Region for Settings › Team."
  value       = var.region
}

output "prefix" {
  description = "Prefix for Settings › Team."
  value       = var.prefix
}

output "make_access_key" {
  description = "The command each teammate's key is made with (by an admin, or the teammate with console access)."
  value       = { for t, u in aws_iam_user.teammate : t => "aws iam create-access-key --user-name ${u.name}" }
}
