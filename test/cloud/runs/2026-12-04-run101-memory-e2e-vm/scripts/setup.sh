#!/usr/bin/env bash
# Run 101: prepare a fresh Ubuntu 24.04 CPU VM: build tools, Rust, Postgres, MariaDB, MongoDB, MinIO.
# MinIO download URLs answered HTTP 410 on 2026-12-04; the S3 tests then ran against moto:
#   python3 -m venv ~/moto && ~/moto/bin/pip install "moto[server]" boto3 && ~/moto/bin/moto_server -H 127.0.0.1 -p 9000
#   (bucket cluaiz-test made with boto3). The release build needs --no-default-features on a CPU VM.
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
sudo apt-get update -q
sudo apt-get install -yq build-essential cmake pkg-config libssl-dev git curl clang python3 python3-pip \
  postgresql mariadb-server gnupg zstd libgomp1
curl -fsSL https://www.mongodb.org/static/pgp/server-8.0.asc | sudo gpg --batch --yes -o /usr/share/keyrings/mongodb-8.gpg --dearmor
echo "deb [ signed-by=/usr/share/keyrings/mongodb-8.gpg ] https://repo.mongodb.org/apt/ubuntu noble/mongodb-org/8.0 multiverse" | sudo tee /etc/apt/sources.list.d/mongodb-org-8.0.list
sudo apt-get update -q && sudo apt-get install -yq mongodb-org
sudo systemctl enable --now mongod postgresql mariadb
curl -fsSL -o /tmp/minio https://dl.min.io/server/minio/release/linux-amd64/minio && sudo install /tmp/minio /usr/local/bin/minio
curl -fsSL -o /tmp/mc https://dl.min.io/client/mc/release/linux-amd64/mc && sudo install /tmp/mc /usr/local/bin/mc
mkdir -p ~/minio-data
nohup env MINIO_ROOT_USER=testadmin MINIO_ROOT_PASSWORD=testsecret123 minio server ~/minio-data --address 127.0.0.1:9000 > ~/minio.log 2>&1 &
sudo -u postgres psql -c "CREATE USER cluaiz WITH PASSWORD 'cluaiz' SUPERUSER;" || true
sudo -u postgres psql -c "CREATE DATABASE cluaiz_test OWNER cluaiz;" || true
sudo -u postgres psql -c "CREATE DATABASE cluaiz_e2e OWNER cluaiz;" || true
sudo mysql -e "CREATE DATABASE IF NOT EXISTS cluaiz_test; CREATE USER IF NOT EXISTS 'cluaiz'@'localhost' IDENTIFIED BY 'cluaiz'; GRANT ALL ON *.* TO 'cluaiz'@'localhost'; FLUSH PRIVILEGES;"
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
sleep 3; mc alias set local http://127.0.0.1:9000 testadmin testsecret123 && mc mb -p local/cluaiz-test
git clone -q repo.bundle cluaiz && cd cluaiz && git remote set-url origin https://github.com/cluaiz/cluaiz.git
git submodule update --init --depth 50 engine/llama/llama.cpp || git submodule update --init engine/llama/llama.cpp
