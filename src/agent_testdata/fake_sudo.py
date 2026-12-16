# A stand-in for `sudo`, for the tests of running the AI agents as another user. It takes the command lines
# Limoniter gives sudo and runs what they ask on this computer, as the same user, keeping what sudo would decide:
#   -n          never ask: it fails with "a password is required" unless FAKE_SUDO_RULE is set (a rule is there);
#   -S -p ''    read the password from the input, one byte at a time (as sudo does, so the rest of the input is
#               left for the program), and refuse it unless its SHA-1 is FAKE_SUDO_PASSWORD_SHA1 (the
#               test's wrapper script holds the hash, so no file of a test holds the password);
#   -u USER -H  who it runs as (kept in the log, and the user the run is for);
#   --preserve-env=NAMES   the only variables of its own environment the program is given, apart from PATH.
# FAKE_SUDO_LOG is a file each command line is kept in (as JSON, so what is on the command line can be checked);
# FAKE_SUDO_ENV_LOG is one that gets the names, never the values, of the variables the program is given.
import hashlib
import json
import os
import sys

args = sys.argv[1:]
log = os.environ.get("FAKE_SUDO_LOG")
if log:
    with open(log, "a") as out:
        out.write(json.dumps(args) + "\n")

user = None
never = False
read_password = False
keep = []
while args:
    word = args.pop(0)
    if word == "-u":
        user = args.pop(0)
    elif word == "-H":
        pass
    elif word == "-n":
        never = True
    elif word == "-S":
        read_password = True
    elif word == "-p":
        args.pop(0)
    elif word.startswith("--preserve-env="):
        keep = word.split("=", 1)[1].split(",")
    elif word == "--":
        break
    else:
        sys.stderr.write("fake sudo: unknown option " + word + "\n")
        sys.exit(1)

if read_password:
    line = b""
    while True:
        one = os.read(0, 1)
        if not one or one == b"\n":
            break
        line += one
    if hashlib.sha1(line).hexdigest() != os.environ.get("FAKE_SUDO_PASSWORD_SHA1"):
        sys.stderr.write("Sorry, try again.\nsudo: 1 incorrect password attempt\n")
        sys.exit(1)
elif never and not os.environ.get("FAKE_SUDO_RULE"):
    sys.stderr.write("sudo: a password is required\n")
    sys.exit(1)

env = {name: os.environ[name] for name in keep + ["PATH"] if name in os.environ}
env["HOME"] = "/home/" + str(user)
env["USER"] = str(user)
if os.environ.get("FAKE_SUDO_ENV_LOG"):
    with open(os.environ["FAKE_SUDO_ENV_LOG"], "a") as out:
        out.write(json.dumps(sorted(env)) + "\n")
os.execvpe(args[0], args, env)
