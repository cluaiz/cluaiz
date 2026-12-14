from pathlib import Path
import os, subprocess, sys, tempfile
run = Path(__file__).resolve().parent
repo = run.parents[3]
with tempfile.TemporaryDirectory(prefix="cluaiz-r133-workspace-") as home:
    env = dict(os.environ, CLUAIZ_HOME=home, CLUAIZ_PORT="8011", TEMP=home, TMP=home)
    with (run / "workspace-focused.txt").open("xb") as log:
        try:
            test = subprocess.run([sys.argv[1], "workspace::"], cwd=repo, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=120)
            code = test.returncode
        except subprocess.TimeoutExpired:
            code = 124
    (run / "workspace-focused-exit.txt").write_text(str(code) + "\n")
