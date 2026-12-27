# Builds turnlilt-caption-engine against llama.cpp at the revision in llama.json, from the source that
# scripts/fetch-models.mjs puts into .tools. Static libraries, Metal and no network code.
cmake_minimum_required(VERSION 3.20)
project(turnlilt-caption-engine LANGUAGES C CXX)

set(LLAMA_DIR "" CACHE PATH "The llama.cpp source")
if(NOT EXISTS "${LLAMA_DIR}/include/llama.h")
  message(FATAL_ERROR "LLAMA_DIR is not the llama.cpp source")
endif()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

set(BUILD_SHARED_LIBS OFF)
set(LLAMA_BUILD_COMMON OFF)
set(LLAMA_BUILD_TOOLS OFF)
set(LLAMA_BUILD_EXAMPLES OFF)
set(LLAMA_BUILD_TESTS OFF)
set(LLAMA_BUILD_SERVER OFF)
set(LLAMA_BUILD_APP OFF)
set(LLAMA_BUILD_UI OFF)
set(LLAMA_OPENSSL OFF)
set(LLAMA_TOOLS_INSTALL OFF)
set(LLAMA_TESTS_INSTALL OFF)
set(GGML_METAL ON)
set(GGML_METAL_EMBED_LIBRARY ON)
set(GGML_RPC OFF)
# Its own kernels would need a second notice, and the model runs on the GPU.
set(GGML_LLAMAFILE OFF)
# For every Mac that the app runs on, not only the one that builds it.
set(GGML_NATIVE OFF)
set(GGML_OPENMP OFF)
add_subdirectory("${LLAMA_DIR}" llama EXCLUDE_FROM_ALL)

add_executable(turnlilt-caption-engine caption_engine.cpp)
target_link_libraries(turnlilt-caption-engine PRIVATE llama)
