#!/bin/sh
set -eu
cd "$(dirname "$0")"
scripts/build
exec build/goosetune "$@"
