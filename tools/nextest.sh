# 给 quick.sh 和 check.sh 用：准备好排队跑检查的工具 cargo-nextest，记下每次的结果，没过的才能单独重跑。
# 选它的理由见 docs/选型.md，怎么排队见 .config/nextest.toml。
v=0.9.154
sum=4168dffaa1d41dd9490c7027e4f59fe654d0a139cebcc96bf418d42c7c4b0e31
export NEXTEST_STATE_DIR="$PWD/target/nextest/state"
mkdir -p target/nextest
if ! cargo nextest --version 2>/dev/null | grep -q "$v"; then
  echo "第一次用，先下载 cargo-nextest $v"
  curl -sSfL "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$v/cargo-nextest-$v-x86_64-unknown-linux-gnu.tar.gz" -o target/nextest/tool.tgz &&
    echo "$sum  target/nextest/tool.tgz" | sha256sum -c --quiet && tar xzf target/nextest/tool.tgz -C "$(dirname "$(command -v cargo)")" cargo-nextest || exit 1
fi
printf '[experimental]\nrecord = true\n[record]\nenabled = true\n' >target/nextest/user.toml
run=(cargo nextest --user-config-file "$PWD/target/nextest/user.toml")
