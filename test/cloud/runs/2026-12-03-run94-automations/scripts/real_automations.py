"""Owner's home, port 8000: the moved automations and runs read back, and one run by hand."""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import cep, check  # noqa: E402
ws = cep("workspace.get", {})
print("workspace:", ws)
names = [a["name"] for a in cep("automations.list", {})["automations"]]
check("both moved automations listed", names == ["ab", "new-flow"], names)
runs = cep("automations.runs", {"name": "new-flow", "limit": 50})["runs"]
check("7 moved runs listed", len(runs) == 7, len(runs))
one = cep("automations.run_get", {"run_id": runs[-1]["run_id"]})
check("a moved run reads with its steps", one["run"]["status"] == "succeeded" and len(one["steps"]) == 1 and one["trigger"]["kind"] == "manual", json.dumps(one)[:300])
started = cep("automations.run", {"name": "new-flow"})
for _ in range(50):
    got = cep("automations.run_get", {"run_id": started["run_id"]})
    if got["run"]["status"] in ("succeeded", "failed"):
        break
    time.sleep(0.2)
check("new run by hand succeeded", got["run"]["status"] == "succeeded", got["run"])
check("8 runs now", len(cep("automations.runs", {"name": "new-flow", "limit": 50})["runs"]) == 8)
print("DONE, failed:", check.failed)
