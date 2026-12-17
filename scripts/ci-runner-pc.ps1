# Runs the CI jobs of the private repository on this PC (infra/ci-runner).
#   .\scripts\ci-runner-pc.ps1 -Register   once: registers the runner with GitHub
#   .\scripts\ci-runner-pc.ps1             starts it and sends the CI jobs here
#   .\scripts\ci-runner-pc.ps1 -Stop       stops it; CI runs at GitHub again
# Stop it before the repository is made public: a public repository must not
# have a self-hosted runner, anyone could send it code in a pull request.
param([switch]$Register, [switch]$Stop)

$ErrorActionPreference = 'Stop'
$repo = 'oleksandrmelnychenko/gmed-crm'
$name = 'gmed-ci-runner'
$image = 'gmed-ci-runner:local'
$context = Join-Path (Split-Path -Parent $PSScriptRoot) 'infra/ci-runner'

function Invoke-Checked([string]$What, [scriptblock]$Command) {
  & $Command
  if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE" }
}

if ($Stop) {
  if ((gh variable list --repo $repo --json name --jq '.[].name') -contains 'CI_RUNNER') {
    Invoke-Checked 'gh variable delete' { gh variable delete CI_RUNNER --repo $repo }
  }
  if (docker ps -aq --filter "name=^$name$") { Invoke-Checked 'docker rm' { docker rm -f $name | Out-Null } }
  Write-Host 'Runner stopped, CI runs at GitHub.'
  exit 0
}

$visibility = gh repo view $repo --json visibility --jq .visibility
if ($visibility -ne 'PRIVATE') { throw "The repository is $visibility; the runner is only for the private repository." }

Invoke-Checked 'docker build' { docker build --quiet --tag $image $context | Out-Null }

if ($Register) {
  $token = gh api --method POST "repos/$repo/actions/runners/registration-token" --jq .token
  if ($LASTEXITCODE -ne 0) { throw 'No registration token.' }
  Invoke-Checked 'register' { $token | docker run --rm -i -v gmed-ci-cache:/cache $image register "https://github.com/$repo" }
  $token = $null
}

if (docker ps -aq --filter "name=^$name$") { Invoke-Checked 'docker rm' { docker rm -f $name | Out-Null } }
Invoke-Checked 'docker run' {
  docker run -d --name $name --restart unless-stopped --privileged --cpus 14 --memory 24g --shm-size 2g `
    -v gmed-ci-cache:/cache -v gmed-ci-docker:/var/lib/docker -v gmed-ci-home:/home/runner $image run | Out-Null
}
Invoke-Checked 'gh variable set' { gh variable set CI_RUNNER --repo $repo --body 'gmed-pc' }
Write-Host 'Runner started, CI runs on this PC.'
