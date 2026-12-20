"""Compare recorded CEP and model responses from the run directory."""
from pathlib import Path
import json
import re


def read(name):
    return json.loads(Path("results",name+".json").read_text(encoding="utf-8"))


def direct(name):
    return read("final_"+name)["result"]


links = direct("link")["items"]
assert links[:4] == ["/domains", "/protocols", "/numbers", "/about"]
assert direct("title")["items"] == ["Example Domains"]
assert direct("markup")["items"] == ['<h1 id="example-domains">Example Domains</h1>']
assert direct("empty")["items"] == []
assert direct("invalid")["status"] == "error"
assert "Example Domains" in direct("legacy")["title"]
assert not direct("link")["truncated"]
assert read("busy")["http_error"] == 429
observed = []
for name in ["captured_chat","iana_chat"]:
    reply = read(name)["choices"][0]["message"]["content"]
    hrefs = re.findall(r"`([^`]+)`",reply)
    observed.append(dict(name=name,entries=len(hrefs),unique=len(set(hrefs)),exact=hrefs==links,
                         omitted=[x for x in set(links) if hrefs.count(x)<links.count(x)]))
print(json.dumps(dict(direct_pass=6,links=len(links),unique=len(set(links)),answers=observed,
                      queued_http=read("busy")["http_error"],first_timeout="TimeoutError" in Path("results/probe.log").read_text())))
for name in ["captured_chat","iana_chat"]:
    answer = read(name)["choices"][0]["message"]["content"]
    assert re.findall(r"`([^`]+)`",answer) == links
assert read("captured_chat")["id"] != read("iana_chat")["id"]
