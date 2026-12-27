# Qwen4 on NVIDIA cards older than Hopper: send SGLang's packed sparse decode to its Triton
# kernel, as sgl-project/sglang pull request 59121 does. The kernel it takes otherwise does not
# build there. Changes nothing when already applied or when SGLang's own code has moved on.
import importlib.util
import pathlib
import shutil

spec = importlib.util.find_spec("sglang")
root = pathlib.Path(spec.submodule_search_locations[0])
path = root / "srt/layers/attention/qwen_sparse_attn_backend.py"
old = """            v_scales=None if kv_scales is None else kv_scales[1],
        )
        if is_hip():
"""
new = """            v_scales=None if kv_scales is None else kv_scales[1],
        )
        # Local patch (sglang PR 59121): the vendored CuTe kernel does not
        # build on pre-Hopper GPUs and flash_attn is not installed.
        if is_hip() or (
            torch.cuda.get_device_capability()[0] < 9
            and importlib.util.find_spec("flash_attn") is None
        ):
"""
if path.is_file() and importlib.util.find_spec("flash_attn") is None:
    text = path.read_text()
    if "Local patch (sglang PR 59121)" not in text and text.count(old) == 1:
        shutil.copy(path, path.with_suffix(".py.orig"))
        patched = text.replace(old, new)
        patched = patched.replace("\nimport torch\n", "\nimport importlib.util\n\nimport torch\n", 1)
        path.write_text(patched)
        print("patched")
