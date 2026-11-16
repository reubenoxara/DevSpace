variable "region" {
  description = "AWS region for the lock bucket."
  type        = string
  default     = "eu-west-2"
}

variable "bucket_name" {
  description = "Name of the S3 bucket that holds DevSpace's team locks. Bucket names are global, so pick one nobody else has."
  type        = string
}

variable "prefix" {
  description = "Folder in the bucket for lock objects. Must match the prefix set in DevSpace's Settings › Team, ending in a slash."
  type        = string
  default     = "locks/"

  validation {
    condition     = can(regex("^[a-z0-9][a-z0-9/_-]*/$", var.prefix))
    error_message = "The prefix is lower-case letters, digits, '-', '_' and '/', and ends in '/'."
  }
}

variable "teammates" {
  description = "Short names of the teammates who use DevSpace. Each gets an IAM user devspace-lock-<name>, with no access key: they make their own (see README.md)."
  type        = set(string)

  validation {
    condition     = alltrue([for t in var.teammates : can(regex("^[a-z0-9][a-z0-9-]{0,40}$", t))])
    error_message = "Teammate names are lower-case letters, digits and '-', up to 41 characters."
  }
}

variable "expire_after_days" {
  description = "Delete lock objects not written for this many days. A held lock is rewritten every few minutes, so this only clears old released ones."
  type        = number
  default     = 30
}
