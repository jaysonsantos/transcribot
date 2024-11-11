ZIG_TARGET = x86_64-linux-gnu
.cache/whisper-cpp: .cache/whisper-cpp-repo Makefile
	@make UNAME_S=Linux CC="zig cc --target=$(ZIG_TARGET) -msse3" CXX="zig c++ --target=$(ZIG_TARGET) -msse3" -C .cache/whisper-cpp-repo -j 4 main || true
	@test -f .cache/whisper-cpp-repo/main
	@cp .cache/whisper-cpp-repo/main .cache/whisper-cpp

.cache/whisper-cpp-repo:
	@echo "Cloning whisper-cpp repo"
	@mkdir -p .cache
	@git clone https://github.com/ggerganov/whisper.cpp .cache/whisper-cpp-repo