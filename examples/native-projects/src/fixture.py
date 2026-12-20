"""Local PTY fixture. Input is data only. Never evaluate terminal commands."""
import os, sys, time
project, agent = sys.argv[1:]
for i in range(64):
    print(f"  {i:02}  route sample · {project} · north ridge")
print("\033[2J\033[H", end="")
print(f"\033[1;36m{agent}\033[0m   {project}   /   local fixture   ·   pid {os.getpid()}\n")
print("› Keep the camera position when a route reopens.\n")
print("\033[35m●\033[0m Checking the saved view and fallback path.")
print("  ├─ src/routes.rs")
print("  └─ tests/viewport.rs\n")
print("\033[34m  src/routes.rs\033[0m")
print("\033[31m  − let view = Camera::default();\033[0m")
print("\033[32m  + let view = route.saved_view()")
print("  +     .unwrap_or_default();\033[0m\n")
print("  \033[32m✓\033[0m restore_view    \033[32m✓\033[0m empty_route    界")
print("\nFixture commands: size, stream, or type to echo.\n")
while True:
    print("\033[36m❯\033[0m ", end="", flush=True)
    line = sys.stdin.readline()
    if not line:
        break
    if line == "size\n":
        print(os.get_terminal_size())
    elif line == "stream\n":
        for i in range(100):
            print(f"sample {i:03d} · ridge scan")
            time.sleep(.025)
    else:
        print("Received", repr(line.rstrip()))
