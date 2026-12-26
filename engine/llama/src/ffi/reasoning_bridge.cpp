// C ABI only: all reasoning state and forcing belong to llama.cpp's sampler.
#include "reasoning-budget.h"
#include <memory>
#include <vector>

extern "C" llama_sampler * cluaiz_reasoning_wrap(
        llama_sampler * chain, const llama_vocab * vocab, const char * start,
        const char * end, const char * const * also_ends, size_t n_also, const char * forced,
        int32_t budget, bool inside,
        llama_sampler ** reasoning) noexcept {
    *reasoning = nullptr;
    if (!end[0]) { return chain; }
    try {
        const auto start_tokens = common_tokenize(vocab, start, false, true);
        const auto end_tokens = common_tokenize(vocab, end, false, true);
        const auto forced_tokens = common_tokenize(vocab, forced, false, true);
        std::vector<llama_tokens> ends = { end_tokens };
        for (size_t i = 0; i < n_also; i++) {
            ends.push_back(common_tokenize(vocab, also_ends[i], false, true));
        }
        if (end_tokens.empty() || forced_tokens.empty()) { return nullptr; }
        using owner = std::unique_ptr<llama_sampler, decltype(&llama_sampler_free)>;
        owner gate(common_reasoning_budget_init(vocab, {start_tokens}, ends,
            forced_tokens, budget, inside ? REASONING_BUDGET_COUNTING : REASONING_BUDGET_IDLE),
            llama_sampler_free);
        auto params = llama_sampler_chain_default_params();
        params.no_perf = true;
        owner root(llama_sampler_chain_init(params), llama_sampler_free);
        if (!gate || !root) { return nullptr; }
        auto * borrowed = gate.get();
        llama_sampler_chain_add(root.get(), gate.get());
        gate.release();
        // The old chain already accepted prompt history. The new gate starts at
        // the rendered prompt's state and sees only generated tokens.
        llama_sampler_chain_add(root.get(), chain);
        *reasoning = borrowed;
        return root.release();
    } catch (...) {
        // On failure before attachment, the caller still owns the original chain.
        return nullptr;
    }
}

extern "C" bool cluaiz_reasoning_force(llama_sampler * sampler) noexcept {
    return common_reasoning_budget_force(sampler);
}

// Thinking is over although the gate has not seen its end: a new start tag opens it again
extern "C" void cluaiz_reasoning_close(llama_sampler * sampler) noexcept {
    if (!sampler) { return; }
    const auto state = common_reasoning_budget_get_state(sampler);
    if (state != REASONING_BUDGET_IDLE && state != REASONING_BUDGET_DONE) {
        llama_sampler_reset(sampler);
    }
}

extern "C" bool cluaiz_reasoning_is_open(const llama_sampler * sampler) noexcept {
    return sampler && common_reasoning_budget_get_state(sampler) == REASONING_BUDGET_COUNTING;
}

extern "C" bool cluaiz_reasoning_is_forcing(const llama_sampler * sampler) noexcept {
    return sampler && common_reasoning_budget_get_state(sampler) == REASONING_BUDGET_FORCING;
}
