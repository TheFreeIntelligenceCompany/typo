# typo in assembly. Targets: build (default), test, size, bench, clean.
# Run from this folder or with `make -C asm`. All output goes to build/.
NASM  ?= nasm
LD    ?= ld
RUST  ?= $(abspath ../target/release/typo)

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -1)
NASMFLAGS := -f elf64 -Ox -Werror -DTYPO_VERSION='"$(VERSION)"'
LDFLAGS := -static -nostdlib -z noexecstack -z separate-code -z max-page-size=4096 --build-id=none

SRC  := $(sort $(wildcard src/*.asm))
OBJ  := $(SRC:src/%.asm=build/%.o)
# NASM 2.16 leaves %include files out of -MD, so every object depends on all of them
INC  := $(wildcard inc/*.inc src/*.inc)
# assembly test programs: the core without its command line, plus one test file
TESTSRC := $(sort $(wildcard tests/*.asm))
TESTBIN := $(TESTSRC:tests/%.asm=build/%)

.PHONY: build test size bench clean
.DELETE_ON_ERROR:
build: build/typo

build/typo: build/typo.debug
	strip -o $@ $<
build/typo.debug: $(OBJ)
	$(LD) $(LDFLAGS) -o $@ $(OBJ)

# -MD records the incbin files, so that a change to one rebuilds its users
build/%.o: src/%.asm $(INC) Makefile ../Cargo.toml | build/.dir
	$(NASM) $(NASMFLAGS) -MD build/$*.d -MQ $@ -MP -o $@ $<
build/test_%.o: tests/%.asm $(INC) Makefile | build/.dir
	$(NASM) $(NASMFLAGS) -MD build/test_$*.d -MQ $@ -MP -o $@ $<
$(TESTBIN): build/%: build/test_%.o $(filter-out build/main.o,$(OBJ))
	$(LD) $(LDFLAGS) -o $@ $^
# where the models of each provider start in the catalog
CATALOG := ../data/chat-models.jsonl
build/catalog.inc: $(CATALOG) Makefile | build/.dir
	LC_ALL=C awk '{ name = $$0; sub(/.*"provider":"/, "", name); sub(/".*/, "", name); \
	  if (name != last) printf "    PROVIDER \"%s\", %d\n", name, at; last = name; at += length($$0) + 1 }' $< >$@
build/session_models.o: build/catalog.inc
build/.dir:
	mkdir -p build && touch $@

test: build/typo $(TESTBIN)
	TYPO_ASM=$(abspath build/typo) TYPO_RUST=$(RUST) python3 tests/run.py $(TESTS)

size: build/typo
	@python3 scripts/size.py build/typo
bench: build/typo
	@python3 scripts/bench.py build/typo $(RUST)
clean:
	rm -rf build

-include $(wildcard build/*.d)
.SECONDARY:
