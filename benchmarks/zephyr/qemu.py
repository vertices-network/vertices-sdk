"""Run one qemu_riscv32 console round. Zephyr stays idle after main returns."""
import subprocess
import sys
from threading import Timer


def run(image):
    command = ["qemu-system-riscv32", "-machine", "virt", "-bios", "none",
               "-m", "256", "-nographic", "-monitor", "none", "-kernel", image]
    with subprocess.Popen(command, stdout=subprocess.PIPE) as process:
        timer = Timer(180, process.kill)
        timer.start()
        try:
            for raw in process.stdout:
                line = raw.decode("ascii", "replace").strip()
                print(line, flush=True)
                if line.startswith("done,"):
                    return
            raise SystemExit("QEMU stopped or timed out before the round completed")
        finally:
            timer.cancel()
            process.terminate()


if __name__ == "__main__":
    run(sys.argv[1])
