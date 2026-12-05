#!/bin/sh
set -eu
PORT="${PORT:-3001}"
export PORT
/usr/local/bin/arena-match &
exec nginx -g "daemon off;"
