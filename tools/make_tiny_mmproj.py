# Tiny RANDOM-weight Gemma-3 vision projector (mmproj, 0.1 MB) that the REAL llama-server accepts together with tools/make_tiny_gemma3.py's text model
# (projection_dim 64 = its embedding width). With it the CI can start TWO real engines that both run in multimodal mode ("27B-style" and "4B-style").
# usage: make_tiny_mmproj.py <out.gguf>
import sys
import numpy as np, gguf
OUT = sys.argv[1] if len(sys.argv) > 1 else "tiny-mmproj.gguf"
E, FF, H, L, PROJ, IMG, PATCH = 32, 64, 4, 1, 64, 56, 14          # 56 / 14 = 4 x 4 patches -> pooled to 1 token (scale factor 4)
w = gguf.GGUFWriter(OUT, "clip")
w.add_name("tiny-mmproj"); w.add_file_type(1)
w.add_bool("clip.has_vision_encoder", True); w.add_string("clip.projector_type", "gemma3")
w.add_uint32("clip.vision.image_size", IMG); w.add_uint32("clip.vision.patch_size", PATCH); w.add_uint32("clip.vision.embedding_length", E)
w.add_uint32("clip.vision.feed_forward_length", FF); w.add_uint32("clip.vision.projection_dim", PROJ); w.add_uint32("clip.vision.block_count", L)
w.add_uint32("clip.vision.attention.head_count", H); w.add_float32("clip.vision.attention.layer_norm_epsilon", 1e-6)
w.add_array("clip.vision.image_mean", [0.5, 0.5, 0.5]); w.add_array("clip.vision.image_std", [0.5, 0.5, 0.5])
w.add_uint32("clip.vision.projector.scale_factor", 4)
r = np.random.default_rng(1)
def t(*s, dt=np.float16): return (r.standard_normal(s) * 0.05).astype(dt)
n_pos = (IMG // PATCH) ** 2
w.add_tensor("v.patch_embd.weight", t(E, 3, PATCH, PATCH)); w.add_tensor("v.patch_embd.bias", t(E, dt=np.float32))
w.add_tensor("v.position_embd.weight", t(n_pos, E, dt=np.float32))   # added to f32 activations: must be f32
w.add_tensor("v.post_ln.weight", np.ones(E, np.float32)); w.add_tensor("v.post_ln.bias", np.zeros(E, np.float32))
w.add_tensor("mm.soft_emb_norm.weight", np.ones(E, np.float32)); w.add_tensor("mm.input_projection.weight", t(E, PROJ))
for i in range(L):
    p = f"v.blk.{i}."
    for n in ("attn_q", "attn_k", "attn_v", "attn_out"): w.add_tensor(p + n + ".weight", t(E, E)); w.add_tensor(p + n + ".bias", t(E, dt=np.float32))
    for n in ("ln1", "ln2"): w.add_tensor(p + n + ".weight", np.ones(E, np.float32)); w.add_tensor(p + n + ".bias", np.zeros(E, np.float32))
    w.add_tensor(p + "ffn_up.weight", t(FF, E)); w.add_tensor(p + "ffn_up.bias", t(FF, dt=np.float32))
    w.add_tensor(p + "ffn_down.weight", t(E, FF)); w.add_tensor(p + "ffn_down.bias", t(E, dt=np.float32))
w.write_header_to_file(); w.write_kv_data_to_file(); w.write_tensors_to_file(); w.close()
print("ok")
