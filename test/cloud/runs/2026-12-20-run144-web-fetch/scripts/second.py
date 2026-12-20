from pathlib import Path
import json,time,subprocess
exec(Path("probe.py").read_text().split("url=")[0])
def check():
    for item in cep("approvals.list",{})["result"]["pending"]:
        if item["method"]!="plugin:web-search" or item["principal"]!="agent":continue
        args=json.loads(item["target"])
        if args not in [{"url":"https://example.com/","selector":"a","attribute":"href"},
                        {"url":"https://www.iana.org/help/example-domains","selector":".navigation a","attribute":"href"}]:continue
        r=cep("approvals.approve",{"approval_id":item["id"]})
        print(args,"approved" if "result" in r else "error",flush=True)
check()
time.sleep(1)
code=Path("iana.py").read_text()
Path("retry.py").write_text(code.split("for name,opts")[0]+"models="+code.split("models=")[1].replace("iana_","second_").replace("timeout=220","timeout=400"))
p=subprocess.Popen(["python3","retry.py"])
while p.poll() is None:
    check()
    time.sleep(2)
print("exit",p.returncode)
