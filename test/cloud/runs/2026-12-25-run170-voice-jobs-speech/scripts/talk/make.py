"""The conversations. kind, language, agents (done: the job is over at the next turn, busy: it still works), turns"""
import json, sys
T = {
"clear": ("busy", {
 "en": [["Check on the web when the next solar eclipse can be seen from Spain."], ["Write a two page summary about the history of the bicycle."], ["I need an automation that reminds me every Friday at five to back up my photos."]],
 "hi": [["पता करो कि आधार कार्ड में पता बदलने के लिए अभी कौन से कागज़ लगते हैं।"], ["मेरे लिए पढ़ाई का एक हफ्ते का टाइम टेबल लिखवाओ।"], ["रोज़ रात दस बजे मुझे दवाई की याद दिलाने वाला ऑटोमेशन बना दो।"]],
 "mix": [["Internet se pata karo ki Delhi ka AQI abhi kitna hai."], ["Ek leave application likhwa do, do din ki chhutti ke liye."], ["Ek automation bana do jo har Monday subah mujhe news ka summary de."]]}),
"unclear": ("busy", {
 "en": [["Can you do that thing for me?"], ["I want something for tomorrow."], ["Get your agent to work on it."]],
 "hi": [["वो वाला काम कर दो।"], ["कल के लिए कुछ बना दो।"], ["मुझे उसके बारे में कुछ चाहिए।"]],
 "mix": [["Bhai wo wala kar do na."], ["Mujhe ek cheez banwani thi."], ["Usko thoda change kar do."]]}),
"misheard": ("busy", {
 "en": [["The brother is not to see the open men, you do."], ["Make the shoe of the cold in my yellow the moment."], ["Search the so that you can for the was."]],
 "hi": [["मेरा पानी कल की ऊपर ढूंढो वाला मेज़ चल दो।"], ["खोज वो नीला करके तीन सो जा बनाओ के।"], ["ब्राउज़र की भाई खोल मत नदी में लगाओ।"]],
 "mix": [["Woh pankha ka email chawal pe kar dena upar wala neela."], ["Search karo jo tha woh se to main hai kya."], ["Automation ke jute me thanda laga ke khol."]]}),
"followup": ("done", {
 "en": [["Find the cheapest train from Delhi to Jaipur on the web.", "Now also check the trains for the way back on Sunday."], ["Find three good beginner guitars on the web.", "Can you look which of them has the best reviews?"], ["Write a short product text for my new coffee shop.", "Make it funnier and add the opening hours, nine to six."]],
 "hi": [["वेब पर दिल्ली से जयपुर की सबसे सस्ती ट्रेन ढूंढो।", "अब रविवार को वापस आने की ट्रेन भी देख लो।"], ["इंटरनेट पर तीन अच्छे गिटार ढूंढो।", "देखो इनमें से सबसे अच्छे रिव्यू किसके हैं।"], ["मेरी नई चाय की दुकान के लिए एक छोटा विज्ञापन लिखवाओ।", "उसे थोड़ा मज़ेदार करवाओ और समय भी जोड़ो, नौ से छह।"]],
 "mix": [["Web pe Delhi se Jaipur ki sabse sasti train dekho.", "Ab Sunday ko wapas aane wali train bhi check kar lo."], ["Internet pe teen acche guitar dhundo.", "Dekho inme se sabse acche reviews kiske hain."], ["Mere naye cafe ke liye ek chhota ad likhwao.", "Usko thoda funny karwao aur timing bhi add karo, nau se chhe."]]}),
"followup_busy": ("busy", {
 "en": [["Make an automation that saves my bank messages in a table.", "It should also send me a total every evening.", "Yes, you have access."], ["Look up hotels in Goa under three thousand on the web.", "Only the ones near the beach, please."]],
 "hi": [["एक ऑटोमेशन बनाओ जो मेरे बैंक के मैसेज टेबल में लिखे।", "वो हर शाम मुझे कुल खर्च भी बताए।", "हाँ, तुम्हें इजाज़त है।"], ["वेब पर गोवा में तीन हज़ार से कम के होटल ढूंढो।", "सिर्फ वो जो बीच के पास हों।"]],
 "mix": [["Ek automation banao jo mere bank ke messages table me likhe.", "Wo har shaam mujhe total kharcha bhi bataye.", "Haan haan, access hai tumhare paas."], ["Web pe Goa me teen hazaar se kam ke hotel dhundo.", "Sirf wo jo beach ke paas ho."]]}),
"different": ("done", {
 "en": [["Find the cheapest train from Delhi to Jaipur on the web.", "Something else: make an automation that reminds me to drink water every two hours."], ["Write a birthday poem for my sister.", "Now look up on the web what a passport renewal costs."]],
 "hi": [["वेब पर दिल्ली से जयपुर की सबसे सस्ती ट्रेन ढूंढो।", "अब एक दूसरा काम, हर दो घंटे में पानी पीने की याद दिलाने वाला ऑटोमेशन बनाओ।"], ["मेरी बहन के जन्मदिन के लिए एक कविता लिखवाओ।", "अब वेब पर देखो कि पासपोर्ट रिन्यू कराने में कितना लगता है।"]],
 "mix": [["Web pe Delhi se Jaipur ki sabse sasti train dekho.", "Ab ek alag kaam, ek automation banao jo har do ghante me paani peene ka reminder de."], ["Meri behen ke birthday ke liye ek poem likhwao.", "Ab web pe dekho passport renew karne me kitna lagta hai."]]}),
"parallel": ("busy", {
 "en": [["Two things: find out on the web what the newest Python version is, and write a packing list for a beach trip."], ["Look up the weather in Oslo for the weekend, and make an automation that turns my notes into a weekly summary."]],
 "hi": [["दो काम हैं: वेब पर सोने का आज का भाव देखो, और मेरे लिए एक भाषण लिखवाओ शादी के लिए।"], ["पेट्रोल का दाम वेब पर देखो और रोज़ सुबह उसे बताने वाला ऑटोमेशन भी बनाओ।"]],
 "mix": [["Do kaam hain, web pe laptop deals dekho aur ek speech likhwa do farewell ke liye."], ["Weather check karo Shimla ka web pe, aur ek automation bana do jo roz subah reminder de."]]}),
"asked": ("busy", {
 "en": [["Can you make me something for the party?", "An invitation text, for Saturday evening at my place."]],
 "hi": [["मेरे लिए वो कुछ लिखवा दो ना।", "नौकरी के लिए एक आवेदन पत्र, दुकान में सेल्समैन का।"]],
 "mix": [["Yaar wo wala dhundwa do.", "Sasta wala washing machine, pandrah hazaar tak, web pe."]]}),
}
out = [{"id": f"{k}-{l}-{i}", "kind": k, "lang": l, "speech": "en" if l == "en" else "hi", "agents": a, "turns": t} for k, (a, ls) in T.items() for l, talks in ls.items() for i, t in enumerate(talks)]
json.dump(out, open(sys.argv[1], "w", encoding="utf-8"), ensure_ascii=False, indent=1); print(len(out), sum(len(o["turns"]) for o in out))
