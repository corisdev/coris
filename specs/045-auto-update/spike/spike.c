// T014a spike (045 research R8, R15): a stand-in for Coris and its update
// helper. As the app it reads ~/Documents (a folder macOS protects) and, when
// `next` names a staged bundle, copies itself out of the bundle and starts
// that copy as the helper. The helper swaps the bundle the way Coris will
// (two renames) and starts the new version's binary directly. Everything is
// written to /tmp/coris-spike/spike.log; the script leaves `next` there
// too, so it never writes into the app's own data folder.

#include <errno.h>
#include <fcntl.h>
#include <mach-o/dyld.h>
#include <spawn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <dirent.h>
#include <time.h>
#include <unistd.h>

#ifndef VERSION
#define VERSION "0"
#endif

extern char **environ;

static char support[1024];
static const char *shared = "/tmp/coris-spike";
static char logpath[1100];

static void say(const char *fmt, ...) {
    FILE *f = fopen(logpath, "a");
    if (!f) return;
    time_t now = time(NULL);
    char stamp[32];
    strftime(stamp, sizeof stamp, "%H:%M:%S", localtime(&now));
    fprintf(f, "%s v%s pid %d: ", stamp, VERSION, getpid());
    va_list args;
    va_start(args, fmt);
    vfprintf(f, fmt, args);
    va_end(args);
    fputc('\n', f);
    fclose(f);
}

static void read_documents(void) {
    char path[1024];
    snprintf(path, sizeof path, "%s/Documents", getenv("HOME"));
    DIR *dir = opendir(path);
    if (!dir) {
        say("documents: %s", strerror(errno));
        return;
    }
    int count = 0;
    while (readdir(dir)) count++;
    closedir(dir);
    say("documents: ok, %d entries", count);
}

static int copy_file(const char *from, const char *to) {
    int in = open(from, O_RDONLY);
    if (in < 0) return -1;
    int out = open(to, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    if (out < 0) {
        close(in);
        return -1;
    }
    char buf[65536];
    ssize_t n;
    while ((n = read(in, buf, sizeof buf)) > 0) {
        if (write(out, buf, (size_t)n) != n) {
            n = -1;
            break;
        }
    }
    close(in);
    close(out);
    return n < 0 ? -1 : 0;
}

static pid_t start(char *const argv[]) {
    pid_t pid;
    int err = posix_spawn(&pid, argv[0], NULL, NULL, argv, environ);
    if (err) {
        say("start %s: %s", argv[0], strerror(err));
        return -1;
    }
    return pid;
}

static int helper(const char *target, const char *staged) {
    sleep(2); // the app has exited by then
    char previous[1100];
    snprintf(previous, sizeof previous, "%s.previous", target);
    if (rename(target, previous) != 0) {
        say("helper: rename %s -> .previous: %s (errno %d)", target, strerror(errno), errno);
        return 1;
    }
    say("helper: rename target -> .previous: ok");
    if (rename(staged, target) != 0) {
        say("helper: rename staged -> target: %s (errno %d)", strerror(errno), errno);
        if (rename(previous, target) != 0) say("helper: rollback failed: %s", strerror(errno));
        return 1;
    }
    say("helper: rename staged -> target: ok");
    char exe[1100];
    snprintf(exe, sizeof exe, "%s/Contents/MacOS/CorisSpike", target);
    char *argv[] = {exe, NULL};
    pid_t pid = start(argv);
    if (pid > 0) {
        int status = 0;
        waitpid(pid, &status, 0);
        say("helper: new version exited with status %d", WEXITSTATUS(status));
    }
    return 0;
}

int main(int argc, char **argv) {
    snprintf(support, sizeof support, "%s/Library/Application Support/CorisSpike", getenv("HOME"));
    if (mkdir(support, 0755) != 0 && errno != EEXIST) {
        mkdir(shared, 0755);
        snprintf(logpath, sizeof logpath, "%s/spike.log", shared);
        say("mkdir %s: %s", support, strerror(errno));
    }
    mkdir(shared, 0755);
    snprintf(logpath, sizeof logpath, "%s/spike.log", shared);

    if (argc >= 4 && strcmp(argv[1], "--helper") == 0) return helper(argv[2], argv[3]);

    char exe[1024];
    uint32_t size = sizeof exe;
    if (_NSGetExecutablePath(exe, &size) != 0) exe[0] = 0;
    say("started as %s", exe);
    read_documents();

    char next[1100];
    snprintf(next, sizeof next, "%s/next", shared);
    FILE *f = fopen(next, "r");
    if (!f) return 0;
    char target[1024] = {0}, staged[1024] = {0};
    if (!fgets(target, sizeof target, f) || !fgets(staged, sizeof staged, f)) {
        fclose(f);
        say("next: unreadable");
        return 1;
    }
    fclose(f);
    unlink(next);
    target[strcspn(target, "\n")] = 0;
    staged[strcspn(staged, "\n")] = 0;

    char helper_path[1100];
    snprintf(helper_path, sizeof helper_path, "%s/helper", support);
    if (copy_file(exe, helper_path) != 0) {
        say("copy helper: %s", strerror(errno));
        return 1;
    }
    char *args[] = {helper_path, "--helper", target, staged, NULL};
    if (start(args) > 0) say("helper started; the app exits");
    return 0;
}
