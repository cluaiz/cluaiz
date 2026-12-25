W=/mnt/work/voicefix; cd $W
if [ ! -d base ]; then git clone -q src base; (cd base; git checkout -q 0a2e18de; rm -rf engine/llama/llama.cpp; cp -r ../src/engine/llama/llama.cpp engine/llama/); fi
add() { cp talk/talk_tests.rs $1/api/src/cep/methods/voice/hands_talk_tests.rs; grep -q talk_tests $1/api/src/cep/methods/voice/hands.rs || printf '#[cfg(test)]\n#[path = "hands_talk_tests.rs"]\nmod talk_tests;\n' >> $1/api/src/cep/methods/voice/hands.rs; }
add base; sed -i 's/standing(&owner.chat, &user_of(&call))/standing(\&owner.chat)/' base/api/src/cep/methods/voice/hands_talk_tests.rs
add src; sed -i "s/tts_language: p.language.clone(),/tts_language: p.language.clone(), heard: Vec::new(),/" src/api/src/cep/methods/voice/hands_talk_tests.rs
for a in ${ARMS:-base src}; do
 T=$W/target$([ $a = base ] && echo -base) SRC=$W/$a ./c.sh talk-$a.log test -p cluaiz-api --no-default-features --lib --no-run; tail -1 logs/talk-$a.log
 cp $(grep -o "/mnt[^)]*cluaiz_api-[0-9a-f]*" logs/talk-$a.log | tail -1) run/talk-$a; done
[ -d run/talkhome ] || { mkdir -p run/talkhome; cp -r /mnt/work/voice-jobs/run/home/tools run/talkhome/; mkdir -p run/talkhome/data; cp -r /mnt/work/voice-jobs/run/home/data/. run/talkhome/data/ 2>/dev/null; }
ls -la run; du -sh run/talkhome/* target
