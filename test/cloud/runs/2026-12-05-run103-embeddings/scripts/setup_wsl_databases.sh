#!/usr/bin/env bash
# Run 103: empty test databases in WSL (run as root). Postgres and MariaDB are the distro's own
# services; MongoDB and MinIO are single binaries started from ~/run103 (downloaded once).
set -e
su postgres -c "psql -v ON_ERROR_STOP=1" <<'SQL'
DROP DATABASE IF EXISTS cluaiz_embed;
DROP ROLE IF EXISTS cluaiz_e;
CREATE ROLE cluaiz_e LOGIN PASSWORD 'cluaiz_e';
CREATE DATABASE cluaiz_embed OWNER cluaiz_e;
SQL
mysql <<'SQL'
DROP DATABASE IF EXISTS cluaiz_embed;
CREATE DATABASE cluaiz_embed;
CREATE USER IF NOT EXISTS 'cluaiz_e'@'%' IDENTIFIED BY 'cluaiz_e';
CREATE USER IF NOT EXISTS 'cluaiz_e'@'localhost' IDENTIFIED BY 'cluaiz_e';
GRANT ALL ON cluaiz_embed.* TO 'cluaiz_e'@'%';
GRANT ALL ON cluaiz_embed.* TO 'cluaiz_e'@'localhost';
FLUSH PRIVILEGES;
SQL
D=/root/run103; mkdir -p $D/mongo-data $D/minio-data
cd $D
if [ ! -x mongod ]; then
  curl -fsSL -o mongo.tgz https://fastdl.mongodb.org/linux/mongodb-linux-x86_64-ubuntu2204-7.0.14.tgz
  tar xzf mongo.tgz && cp mongodb-linux-x86_64-ubuntu2204-7.0.14/bin/mongod . && rm -rf mongo.tgz mongodb-linux-*
fi
if [ ! -x minio ]; then
  curl -fsSL -o minio https://dl.min.io/server/minio/release/linux-amd64/minio && chmod +x minio
fi
if [ ! -x mc ]; then
  curl -fsSL -o mc https://dl.min.io/client/mc/release/linux-amd64/mc && chmod +x mc
fi
pgrep -x mongod >/dev/null || (rm -rf mongo-data/*; nohup ./mongod --dbpath mongo-data --bind_ip 0.0.0.0 --port 27017 > mongod.log 2>&1 &)
pgrep -x minio >/dev/null || (MINIO_ROOT_USER=testadmin MINIO_ROOT_PASSWORD=testsecret123 nohup ./minio server minio-data --address :9000 > minio.log 2>&1 &)
sleep 5
./mc alias set local http://127.0.0.1:9000 testadmin testsecret123 >/dev/null
./mc mb -p local/cluaiz-test >/dev/null
echo "postgres, mariadb, mongod $(pgrep -x mongod), minio $(pgrep -x minio): ready"
# MariaDB looks up the client's host name on every connection; from the Windows host that took over
# the 10 s connect timeout of the store tests. Run 103 turns the lookup off.
printf '[mysqld]\nskip-name-resolve\n' > /etc/mysql/mariadb.conf.d/99-run103.cnf
service mariadb restart
