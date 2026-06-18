# SolarOS Makefile
NASM = nasm
LD = ld
QEMU = qemu-system-x86_64
BUILD_DIR = build
IMG = solaros.img

ASM_FLAGS = -f elf32
LD_FLAGS = -m elf_i386 -Ttext 0x1000 --oformat binary

ASM_SOURCES = \
	kernel.asm \
	initrix.asm \
	disk/read.asm \
	disk/fat12.asm \
	disk/disk_params.asm \
	kernel/print.asm \
	kernel/input.asm \
	kernel/commands.asm \
	kernel/idt.asm \
	kernel/keyboard.asm \
	kernel/error.asm \
	lib/string.asm \
	lib/math.asm \
	drivers/vga.asm \
	drivers/mouse.asm \
	drivers/font.asm \
	gui/desktop.asm \
	gui/start_menu.asm \
	gui/taskbar.asm \
	gui/icons.asm \
	gui/window.asm \
	gui/cursor.asm \
	gui/events.asm \
	gui/draw.asm \
	apps/cmd.asm \
	apps/calc.asm \
	apps/about.asm

.PHONY: all clean run build64 iso64 run64 build64-win prepare64-win

all: $(BUILD_DIR) $(BUILD_DIR)/boot.bin $(BUILD_DIR)/initrix.bin $(BUILD_DIR)/kernel.bin $(IMG)

$(BUILD_DIR):
	mkdir -p $(BUILD_DIR)

$(BUILD_DIR)/boot.bin: boot.asm
	$(NASM) -f bin boot.asm -o $(BUILD_DIR)/boot.bin

$(BUILD_DIR)/initrix.bin: initrix.asm
	$(NASM) -f bin initrix.asm -o $(BUILD_DIR)/initrix.bin

$(BUILD_DIR)/%.o: %.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: disk/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: kernel/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: lib/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: drivers/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: gui/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/%.o: apps/%.asm
	$(NASM) $(ASM_FLAGS) $< -o $@

$(BUILD_DIR)/kernel.bin: kernel.asm
	$(NASM) -f bin kernel.asm -o $@

$(IMG): $(BUILD_DIR)/boot.bin $(BUILD_DIR)/initrix.bin $(BUILD_DIR)/kernel.bin
	dd if=/dev/zero of=$(IMG) bs=512 count=2880 status=none
	dd if=$(BUILD_DIR)/boot.bin of=$(IMG) conv=notrunc status=none
	dd if=$(BUILD_DIR)/initrix.bin of=$(IMG) seek=1 conv=notrunc status=none
	dd if=$(BUILD_DIR)/kernel.bin of=$(IMG) seek=3 conv=notrunc status=none
	@echo "SolarOS build complete"

run: $(IMG)
	$(QEMU) -fda $(IMG)

build64:
	cargo build -p solaros_kernel64 --release

build64-win:
	cargo +nightly-x86_64-pc-windows-gnu build -p solaros_kernel64 --release

prepare64-win: build64-win
	rm -rf $(BUILD_DIR)/iso_root
	mkdir -p $(BUILD_DIR)/iso_root/boot/limine
	cp target/x86_64-solaros/release/solaros_kernel64 $(BUILD_DIR)/iso_root/kernel.elf
	cp limine.conf $(BUILD_DIR)/iso_root/limine.conf
	cp limine.conf $(BUILD_DIR)/iso_root/boot/limine/limine.conf
	cp limine-binary/limine-bios.sys $(BUILD_DIR)/iso_root/boot/limine/
	cp limine-binary/limine-bios-cd.bin $(BUILD_DIR)/iso_root/boot/limine/

iso64: build64
	rm -rf $(BUILD_DIR)/iso_root solaros64.iso
	mkdir -p $(BUILD_DIR)/iso_root/boot/limine
	cp target/x86_64-solaros/release/solaros_kernel64 $(BUILD_DIR)/iso_root/kernel.elf
	cp limine.conf $(BUILD_DIR)/iso_root/limine.conf
	cp limine.conf $(BUILD_DIR)/iso_root/boot/limine/limine.conf
	cp limine-binary/limine-bios.sys $(BUILD_DIR)/iso_root/boot/limine/
	cp limine-binary/limine-bios-cd.bin $(BUILD_DIR)/iso_root/boot/limine/
	xorriso -as mkisofs -b boot/limine/limine-bios-cd.bin -no-emul-boot -boot-load-size 4 -boot-info-table -o solaros64.iso $(BUILD_DIR)/iso_root
	limine-binary/limine-tool-windows-x86/limine.exe bios-install solaros64.iso

run64: iso64
	$(QEMU) -cdrom solaros64.iso -serial stdio -no-reboot -no-shutdown

clean:
	rm -rf $(BUILD_DIR) $(IMG)
