// turnlilt-caption-engine: loads the model in its only argument, sends an empty answer, then answers
// requests on standard input until the app closes it. After llama.cpp fails to compute, it ends: a GPU
// error stays with the backend, and only a new process works again. It opens no device and no connection, writes
// nothing but answers, and logs nothing, because a log could hold the words of a meeting.
//
// Numbers are 32 bits, little endian. A request is the length of the instructions, the length of the
// message and both texts. An answer is a series of messages, each one byte, a length and so many
// bytes. 2 is the next part of the text, sent as soon as it is written. The answer ends with 1 for
// success and the whole text, or with 0 and nothing: then the parts before are no answer.

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <poll.h>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>

#include "llama.h"

namespace {

// The settings that the model was chosen and tested with.
constexpr uint32_t CONTEXT = 8192;
constexpr int MOST_ANSWER_TOKENS = 200;

constexpr uint32_t BATCH = 2048;
constexpr uint32_t LONGEST_TEXT = 1 << 16;

// One sequence answers a request. The other keeps the instructions, so that they are read once.
constexpr llama_seq_id ANSWER = 0;
constexpr llama_seq_id INSTRUCTIONS = 1;

void quiet(ggml_log_level, const char *, void *) {}

bool read_all(void * into, size_t length) {
    char * at = static_cast<char *>(into);
    while (length > 0) {
        const ssize_t got = read(STDIN_FILENO, at, length);
        if (got <= 0) {
            return false;
        }
        at += got;
        length -= static_cast<size_t>(got);
    }
    return true;
}

bool write_all(int out, const void * from, size_t length) {
    const char * at = static_cast<const char *>(from);
    while (length > 0) {
        const ssize_t put = write(out, at, length);
        if (put <= 0) {
            return false;
        }
        at += put;
        length -= static_cast<size_t>(put);
    }
    return true;
}

// Also ends the process while it loads or computes. Only the app holds the other end of the pipe.
// It looks again and again, because on macOS a poll that already waits misses the end once bytes have come in.
void end_with_the_app() {
    std::thread([] {
        pollfd input{STDIN_FILENO, POLLHUP, 0};
        while (poll(&input, 1, 0) <= 0) {
            usleep(50 * 1000);
        }
        _exit(0);
    }).detach();
}

// What a message is.
constexpr uint8_t REFUSED = 0;
constexpr uint8_t DONE = 1;
constexpr uint8_t PART = 2;

bool message(int out, uint8_t kind, const char * text, size_t size) {
    const uint32_t length = static_cast<uint32_t>(size);
    return write_all(out, &kind, 1) && write_all(out, &length, 4) && write_all(out, text, length);
}

struct Engine {
    const llama_vocab * vocab = nullptr;
    llama_context * context = nullptr;
    llama_sampler * sampler = nullptr;
    llama_batch batch{};
    std::string instructions;
    int instruction_tokens = 0;

    // The names of control tokens are only read as such from the template, never from a text.
    bool tokenize(std::vector<llama_token> & tokens, const std::string & text, bool special) {
        const size_t at = tokens.size();
        tokens.resize(at + text.size() + 8);
        const int count = llama_tokenize(vocab, text.data(), static_cast<int32_t>(text.size()), tokens.data() + at,
                                         static_cast<int32_t>(tokens.size() - at), false, special);
        if (count < 0) {
            return false;
        }
        tokens.resize(at + static_cast<size_t>(count));
        return true;
    }

    // Reads tokens into a sequence from a position on. The last one can be asked for what follows.
    bool decode(const std::vector<llama_token> & tokens, int position, llama_seq_id sequence, bool last_logits) {
        for (size_t from = 0; from < tokens.size(); from += BATCH) {
            const size_t count = std::min<size_t>(BATCH, tokens.size() - from);
            batch.n_tokens = static_cast<int32_t>(count);
            for (size_t i = 0; i < count; i++) {
                batch.token[i] = tokens[from + i];
                batch.pos[i] = position + static_cast<int>(from + i);
                batch.n_seq_id[i] = 1;
                batch.seq_id[i][0] = sequence;
                batch.logits[i] = last_logits && from + i + 1 == tokens.size();
            }
            // The caller checked that the text fits, so this is the backend failing.
            if (llama_decode(context, batch) != 0) {
                _exit(1);
            }
        }
        return true;
    }

    // The turns of Gemma 4, as its chat template writes them without a thought block.
    // Each part of the answer goes out before the next one is computed.
    bool translate(const std::string & system, const std::string & user, std::string & text, int out) {
        llama_memory_t memory = llama_get_memory(context);
        if (instruction_tokens == 0 || system != instructions) {
            llama_memory_clear(memory, true);
            instruction_tokens = 0;
            std::vector<llama_token> prefix;
            if (!(tokenize(prefix, "<bos><|turn>", true) && tokenize(prefix, "system\n" + system, false) &&
                  tokenize(prefix, "<turn|>", true) && tokenize(prefix, "\n", false)) ||
                prefix.size() >= CONTEXT || !decode(prefix, 0, INSTRUCTIONS, false)) {
                return false;
            }
            instructions = system;
            instruction_tokens = static_cast<int>(prefix.size());
        }
        std::vector<llama_token> rest;
        if (!(tokenize(rest, "<|turn>", true) && tokenize(rest, "user\n" + user, false) &&
              tokenize(rest, "<turn|>", true) && tokenize(rest, "\n", false) && tokenize(rest, "<|turn>", true) &&
              tokenize(rest, "model\n", false)) ||
            instruction_tokens + rest.size() + MOST_ANSWER_TOKENS > CONTEXT) {
            return false;
        }
        llama_memory_seq_rm(memory, ANSWER, -1, -1);
        llama_memory_seq_cp(memory, INSTRUCTIONS, ANSWER, -1, -1);
        if (!decode(rest, instruction_tokens, ANSWER, true)) {
            return false;
        }
        int position = instruction_tokens + static_cast<int>(rest.size());
        std::vector<char> piece(256);
        for (int i = 0; i < MOST_ANSWER_TOKENS; i++) {
            const llama_token token = llama_sampler_sample(sampler, context, -1);
            if (llama_vocab_is_eog(vocab, token)) {
                return true;
            }
            int length = llama_token_to_piece(vocab, token, piece.data(), static_cast<int32_t>(piece.size()), 0, true);
            if (length < 0) {
                piece.resize(static_cast<size_t>(-length));
                length = llama_token_to_piece(vocab, token, piece.data(), static_cast<int32_t>(piece.size()), 0, true);
                if (length < 0) {
                    return false;
                }
            }
            text.append(piece.data(), static_cast<size_t>(length));
            // Without the app nobody waits for the rest.
            if (!message(out, PART, piece.data(), static_cast<size_t>(length))) {
                _exit(0);
            }
            if (!decode({token}, position++, ANSWER, true)) {
                return false;
            }
        }
        // An answer that did not end may lack the end of the sentence, such as a "not".
        return false;
    }
};

} // namespace

int main(int argc, char ** argv) {
    if (argc != 2) {
        return 2;
    }
    // Only answers may reach the pipe, whatever a library prints.
    const int out = dup(STDOUT_FILENO);
    const int nothing = open("/dev/null", O_WRONLY);
    if (out < 0 || nothing < 0 || dup2(nothing, STDOUT_FILENO) < 0 || dup2(nothing, STDERR_FILENO) < 0) {
        return 1;
    }
    end_with_the_app();
    llama_log_set(quiet, nullptr);
    ggml_log_set(quiet, nullptr);
    // From here on the process ends with _exit: after the model is loaded, the static destructors of
    // ggml abort, and macOS then writes a crash report.
    llama_backend_init();

    llama_model_params model_params = llama_model_default_params();
    model_params.n_gpu_layers = -1;
    // The weights stay in the file. macOS can drop such pages and read them again, but a copy has to
    // be swapped. ON, because AUTO reads the table of the layers (2.3 GB) as a whole.
    model_params.load_mode = LLAMA_LOAD_MODE_MMAP;
    model_params.lazy_mode = LLAMA_LAZY_MODE_ON;
    llama_model * model = llama_model_load_from_file(argv[1], model_params);
    if (model == nullptr) {
        _exit(1);
    }
    llama_context_params context_params = llama_context_default_params();
    context_params.n_ctx = CONTEXT;
    context_params.n_batch = BATCH;
    context_params.n_seq_max = 2;
    // Only the last token of a decode is asked for what follows. llama.cpp wants room for one per sequence.
    context_params.n_outputs_max = 2;
    context_params.kv_unified = true;
    context_params.no_perf = true;
    // swa_full stays on: with the shorter cache, requests of more than 1,536 tokens got other words.

    Engine engine;
    engine.vocab = llama_model_get_vocab(model);
    engine.context = llama_init_from_model(model, context_params);
    if (engine.context == nullptr) {
        _exit(1);
    }
    engine.sampler = llama_sampler_chain_init(llama_sampler_chain_default_params());
    llama_sampler_chain_add(engine.sampler, llama_sampler_init_greedy());
    engine.batch = llama_batch_init(BATCH, 0, 1);

    if (!message(out, DONE, nullptr, 0)) {
        _exit(0);
    }
    std::string system, user;
    uint32_t lengths[2];
    // The system takes the memory back when the process ends, which is faster than freeing it.
    while (read_all(lengths, sizeof(lengths))) {
        if (lengths[0] > LONGEST_TEXT || lengths[1] > LONGEST_TEXT) {
            _exit(1);
        }
        system.resize(lengths[0]);
        user.resize(lengths[1]);
        if (!read_all(system.data(), system.size()) || !read_all(user.data(), user.size())) {
            break;
        }
        std::string text;
        const bool succeeded = engine.translate(system, user, text, out);
        if (!message(out, succeeded ? DONE : REFUSED, text.data(), succeeded ? text.size() : 0)) {
            break;
        }
    }
    _exit(0);
}
