#!/usr/bin/env bash
# Compare the default-profile Java HTTP response's row projection only.
# This is not an HTTP comparison with an Ultrafast-generated application.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
base=${1:-http://127.0.0.1:8080}
curl -fsS --max-time 10 -H 'Accept: application/json' "${base%/}/vets" |
  jq -er '.vetList | sort_by(.id)[] | . as $vet |
    (if .specialties == [] then ["-"] else [.specialties[].name] | sort end)[] |
    [$vet.id, $vet.firstName, $vet.lastName, .] | @tsv' |
  diff -u "$here/vets.tsv" -
printf '%s\n' 'PetClinic Java /vets database projection matches the H2 fixture.'
