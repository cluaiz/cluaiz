#!/usr/bin/env bash
# Run 104: a fresh Ubuntu 24.04 VM: build tools, Rust, and (with SERVERS=1) Postgres, MariaDB, MongoDB 8
# and moto (an S3-compatible server; MinIO's download URLs answer HTTP 410). Then the Engine from the
# repo bundle. Usage: SERVERS=1 bash setup.sh
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
sudo apt-get update -q
sudo apt-get install -yq build-essential cmake pkg-config libssl-dev git curl clang libclang-dev autoconf automake libtool python3 python3-venv zstd libgomp1
if [ "${SERVERS:-0}" = 1 ]; then
  sudo apt-get install -yq postgresql mariadb-server gnupg
  curl -fsSL https://www.mongodb.org/static/pgp/server-8.0.asc | sudo gpg --batch --yes -o /usr/share/keyrings/mongodb-8.gpg --dearmor
  echo "deb [ signed-by=/usr/share/keyrings/mongodb-8.gpg ] https://repo.mongodb.org/apt/ubuntu noble/mongodb-org/8.0 multiverse" | sudo tee /etc/apt/sources.list.d/mongodb-org-8.0.list
  sudo apt-get update -q && sudo apt-get install -yq mongodb-org
  sudo systemctl enable --now mongod postgresql mariadb
  sudo -u postgres psql -c "CREATE USER cluaiz WITH PASSWORD 'cluaiz' SUPERUSER;" || true
  for db in cluaiz_test cluaiz_embed cluaiz_e2e; do sudo -u postgres psql -c "CREATE DATABASE $db OWNER cluaiz;" || true; done
  sudo mysql -e "CREATE DATABASE IF NOT EXISTS cluaiz_test; CREATE DATABASE IF NOT EXISTS cluaiz_embed; CREATE USER IF NOT EXISTS 'cluaiz'@'localhost' IDENTIFIED BY 'cluaiz'; GRANT ALL ON *.* TO 'cluaiz'@'localhost'; FLUSH PRIVILEGES;"
  python3 -m venv ~/moto && ~/moto/bin/pip install -q "moto[server]" boto3
  nohup ~/moto/bin/moto_server -H 127.0.0.1 -p 9000 > ~/moto.log 2>&1 &
  sleep 3
  ~/moto/bin/python -c "import boto3; boto3.client('s3', endpoint_url='http://127.0.0.1:9000', aws_access_key_id='testadmin', aws_secret_access_key='testsecret123', region_name='us-east-1').create_bucket(Bucket='cluaiz-test')"
fi
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal
git clone -q ~/repo.bundle cluaiz && cd cluaiz && git remote set-url origin https://github.com/cluaiz/cluaiz.git
git submodule update --init --depth 50 engine/llama/llama.cpp || git submodule update --init engine/llama/llama.cpp
echo SETUP_DONE
