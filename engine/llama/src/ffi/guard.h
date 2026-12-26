// llama.cpp's calls with their exceptions kept on the C++ side: an exception that reaches Rust ends the whole
// process, so here it becomes an error with its message.
#pragma once

#include <algorithm>
#include <cstring>
#include <exception>

inline void write_error(char * out, size_t size, const char * message) {
    if (out && size > 0) {
        const size_t n = std::min(size - 1, std::strlen(message));
        std::memcpy(out, message, n);
        out[n] = '\0';
    }
}

template <typename F>
bool guarded(char * error, size_t size, F && call) noexcept {
    try {
        call();
        return true;
    } catch (const std::exception & e) {
        write_error(error, size, e.what());
    } catch (...) {
        write_error(error, size, "unknown exception");
    }
    return false;
}
