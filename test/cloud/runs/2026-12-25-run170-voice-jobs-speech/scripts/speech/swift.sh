cd /mnt/work/voicefix/sp; export TMPDIR=/mnt/work/voicefix/tmp HF_HOME=/mnt/work/voicefix/hf OMP_NUM_THREADS=6; P=/mnt/work/voicefix/pyx/bin; [ -d ../pyx ] || { python3 -m venv ../pyx; $P/pip install -q "torch==2.6.0" --index-url https://download.pytorch.org/whl/cpu; $P/pip install -q "transformers<4.54" "optimum[exporters]<1.28" onnx onnxruntime accelerate; }
$P/python - <<'P'
from huggingface_hub import snapshot_download as s, HfApi
i = HfApi().model_info("Oriserve/Whisper-Hindi2Hinglish-Swift"); print(i.sha, i.card_data.license if i.card_data else None)
s("Oriserve/Whisper-Hindi2Hinglish-Swift", revision=i.sha, local_dir="src-swift", ignore_patterns=["*.bin","*.pt"])
P
ls -la src-swift
$P/optimum-cli export onnx --model src-swift --task automatic-speech-recognition-with-past --opset 17 exp-swift 2>&1 | tail -3
cat > q.py <<'P'
import pathlib, shutil
from onnxruntime.quantization import quantize_dynamic, QuantType
s = pathlib.Path("exp-swift")
for kind, t in (("int8", QuantType.QInt8), ("uint8", QuantType.QUInt8)):
    d = pathlib.Path(f"m/swift-{kind}"); (d/"onnx").mkdir(parents=True, exist_ok=True)
    for f in [*s.glob("*.json"), *s.glob("*.txt")]: shutil.copy(f, d)
    for n in ("encoder_model", "decoder_model", "decoder_with_past_model"):
        quantize_dynamic(s/f"{n}.onnx", d/"onnx"/f"{n}_{kind}.onnx", weight_type=t, extra_options={"MatMulConstBOnly": True})
P
$P/python q.py 2>&1 | tail -2; ls -la m/*/onnx; du -sh m/*; echo SWIFTDONE
