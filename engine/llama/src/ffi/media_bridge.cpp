// C ABI only: the calls of llama.cpp's image and audio library (mtmd) that can throw, with their exceptions
// kept on the C++ side. The helpers decode inside the library (llama_process), so decode_bridge.cpp is not in
// between. Each returns false when it threw: `error` says what, and `out` is not written.
#include "guard.h"
#include "mtmd.h"
#include "mtmd-helper.h"

extern "C" {

bool cluaiz_mtmd_init_from_file(const char * path, const llama_model * model, mtmd_context_params params, mtmd_context ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_init_from_file(path, model, params); });
}

bool cluaiz_mtmd_bitmap_init(uint32_t nx, uint32_t ny, const unsigned char * data, mtmd_bitmap ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_bitmap_init(nx, ny, data); });
}

bool cluaiz_mtmd_bitmap_init_from_audio(size_t n_samples, const float * data, mtmd_bitmap ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_bitmap_init_from_audio(n_samples, data); });
}

bool cluaiz_mtmd_tokenize_from_parts(const mtmd_context * ctx, mtmd_input_chunks * output, const mtmd_input_part * const * parts, size_t n_parts, bool add_special, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_tokenize_from_parts(ctx, output, parts, n_parts, add_special); });
}

bool cluaiz_mtmd_encode_chunk(mtmd_context * ctx, const mtmd_input_chunk * chunk, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_encode_chunk(ctx, chunk); });
}

bool cluaiz_mtmd_eval_chunk_single(mtmd_context * ctx, llama_context * lctx, const mtmd_input_chunk * chunk, llama_pos n_past, llama_seq_id seq_id, int32_t n_batch, bool logits_last, llama_pos * new_n_past, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_eval_chunk_single(ctx, lctx, chunk, n_past, seq_id, n_batch, logits_last, new_n_past); });
}

bool cluaiz_mtmd_decode_image_chunk(mtmd_context * ctx, llama_context * lctx, const mtmd_input_chunk * chunk, float * embd, llama_pos n_past, llama_seq_id seq_id, int32_t n_batch, llama_pos * new_n_past, mtmd_helper_post_decode_callback callback, void * user_data, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_decode_image_chunk(ctx, lctx, chunk, embd, n_past, seq_id, n_batch, new_n_past, callback, user_data); });
}

bool cluaiz_mtmd_gen_audio_init(llama_context * lctx, mtmd_context * mctx, mtmd_helper_gen_audio ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_gen_audio_init(lctx, mctx); });
}

bool cluaiz_mtmd_gen_audio_set_input(mtmd_helper_gen_audio * ctx, const mtmd_helper_gen_audio_inp * inp, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_gen_audio_set_input(ctx, inp); });
}

bool cluaiz_mtmd_gen_audio_step_prompt(mtmd_helper_gen_audio * ctx, int32_t n_batch, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_gen_audio_step_prompt(ctx, n_batch); });
}

bool cluaiz_mtmd_gen_audio_step_gen(mtmd_helper_gen_audio * ctx, llama_token sampled, const float * h_state_in, const float ** h_state_out, bool * out_stop, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_gen_audio_step_gen(ctx, sampled, h_state_in, h_state_out, out_stop); });
}

bool cluaiz_mtmd_gen_audio_get_output(mtmd_helper_gen_audio * ctx, int32_t * rate, const char ** data, size_t * len, int64_t * n_samples, int32_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = mtmd_helper_gen_audio_get_output(ctx, rate, data, len, n_samples); });
}

}  // extern "C"
