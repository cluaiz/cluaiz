# note.sh: when the final talks are over: the note's new words, two lanes; and the conversations "after" with the words before
cd /mnt/work/voicefix; while pgrep -x talk-src >/dev/null; do sleep 3; done
cp talk/micro/talk-src-n1-* /tmp/ 2>/dev/null; sed 's/talk-src-/&/' talk/micro.sh > /dev/null
(bash talk/micro.sh n1 1 talk-src note.json; ) & 
(sed 's/H=\$W\/run\/home-m-\$t/&-b/; s/TALK_OUT=\$W\/talk\/micro\/\$t/&-b/' talk/micro.sh > talk/micro-b.sh; bash talk/micro-b.sh n1 1 talk-src note.json) &
wait; bash talk/micro.sh none 2 talk-src after.json; echo NOTE-END >> logs/note.txt
