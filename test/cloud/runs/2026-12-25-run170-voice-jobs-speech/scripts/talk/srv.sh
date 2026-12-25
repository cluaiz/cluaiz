# srv.sh <port>: the server of the talk models, with a home of its own
W=/mnt/work/voicefix; H=$W/run/srvhome; mkdir -p $H/models $H/config
[ -e $H/models/chat ] || ln -s /mnt/work/jobs3/run/home2/models/chat $H/models/chat
[ -e $H/config/settings.json ] || sed 's/"think_mode": "auto"/"think_mode": "off"/' /mnt/work/voice-jobs/run/home/config/settings.json > $H/config/settings.json
export CLUAIZ_HOME=$H CLUAIZ_PORT=$1 CLUAIZ_NONINTERACTIVE=1 NO_COLOR=1
nohup /mnt/work/ready/run/final/cluaiz serve > $W/run/srv.log 2>&1 & echo $! > $W/run/srv.pid
for _ in $(seq 60); do curl -sf -m 2 http://127.0.0.1:$1/health >/dev/null && break; sleep 0.5; done; curl -s http://127.0.0.1:$1/v1/models | head -c 600; tail -5 $W/run/srv.log
