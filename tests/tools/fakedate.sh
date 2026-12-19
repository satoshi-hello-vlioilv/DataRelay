#!/bin/sh
# 段 9g: 指定の日（YYYY-MM-DD の 10:00 UTC）に「いま」をずらして、続くコマンドを流す。tests/tools/fakedate.c を先に作る（その中の使い方）。
# 使い方: sh tests/tools/fakedate.sh 2028-02-29 python -m unittest tests.test_rust_parity   （共有物の場所は FAKEDATE_SO で変えられる）
d=$1; shift
so=${FAKEDATE_SO:-/tmp/fakedate.so}
tgt=$(date -u -d "$d 10:00:00" +%s) || exit 2
now=$(date -u +%s)
FK_OFFSET=$((tgt-now)) LD_PRELOAD=$so "$@"
