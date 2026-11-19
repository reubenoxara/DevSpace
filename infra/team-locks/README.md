# Team locks on S3

The AWS side of DevSpace's team locks (`docs/adr/0014-team-locks-in-s3.md`, tickets in `.scratch/team-locks/`): a private S3 bucket and an IAM user for each teammate, allowed only to read, write and list lock objects under one prefix.

Run it yourself, with your own AWS admin login. DevSpace never runs Terraform and never reads `~/.aws`.

## Set up

```bash
cd infra/team-locks
cp terraform.tfvars.example terraform.tfvars   # set the bucket name and the teammates
terraform init
terraform plan
terraform apply
```

`terraform.tfvars` and the state are git-ignored. The state holds no secrets, since no access keys are made here, but keep it somewhere safe (or move it to a backend) if more than one person will run `apply`.

## Each teammate's key

Terraform makes the users, not their keys: a key made by Terraform would sit in its state in plain text. Make each key by hand, once:

```bash
aws iam create-access-key --user-name devspace-lock-<name>
```

`terraform output make_access_key` prints the command for every teammate. Give each person their own key; they paste it into DevSpace's **Settings › Team** with the bucket, region and prefix from `terraform output`, then press **Test**. To revoke someone, delete their key (or remove them from `teammates` and apply).

## What it makes

- `aws_s3_bucket.locks`: public access blocked, owner-enforced, encrypted at rest, TLS only, no versioning. Lock objects not written for 30 days are deleted (a held lock is rewritten every few minutes).
- `aws_iam_group.team` (`devspace-team-locks`): `s3:GetObject` and `s3:PutObject` on `<bucket>/<prefix>*`, and `s3:ListBucket` on that prefix only. Without `ListBucket`, a lock that doesn't exist reads as "access denied" rather than "not found".
- `aws_iam_user.teammate`: `devspace-lock-<name>` for each teammate, in the group.
