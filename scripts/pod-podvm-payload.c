/* SPDX-License-Identifier: 0BSD */
/*
 * The payload of scripts/pod-podvm-matrix.sh (T-637): a static program in
 * the image of a podvm unit. The image has no shell and no libc.
 *
 *   payload HOST PORT CODE [LISTEN]
 *
 * 1. Connect HOST:PORT (an IPv4 address), send "ping", and read to the end.
 *    The stand-in proxy answers "standin:ping". Another answer: exit 1.
 * 2. With LISTEN: listen on 127.0.0.1:LISTEN, accept one connection in 30 s,
 *    read its first bytes, answer "inbound:" and these bytes. Under the
 *    seccomp backend of podnet pod, the connection comes through the
 *    inbound socket LISTEN.sock. No connection in 30 s: exit 2.
 * 3. Exit CODE.
 *
 * Each step prints one line on stdout. A failed system call prints its
 * name and errno on stderr and exits 1.
 */
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static int fail(const char *what) {
    fprintf(stderr, "payload: %s: %s\n", what, strerror(errno));
    return 1;
}

static int addr(struct sockaddr_in *sa, const char *host, const char *port) {
    memset(sa, 0, sizeof(*sa));
    sa->sin_family = AF_INET;
    sa->sin_port = htons((unsigned short)atoi(port));
    return inet_pton(AF_INET, host, &sa->sin_addr) == 1 ? 0 : -1;
}

static int ask(const char *host, const char *port) {
    struct sockaddr_in sa;
    char got[256];
    size_t n = 0;
    ssize_t r;
    int c;
    if (addr(&sa, host, port) != 0) {
        fprintf(stderr, "payload: %s is not an IPv4 address\n", host);
        return 1;
    }
    c = socket(AF_INET, SOCK_STREAM, 0);
    if (c < 0)
        return fail("socket");
    if (connect(c, (struct sockaddr *)&sa, sizeof(sa)) != 0)
        return fail("connect");
    if (write(c, "ping", 4) != 4)
        return fail("write");
    while (n < sizeof(got) - 1 && (r = read(c, got + n, sizeof(got) - 1 - n)) > 0)
        n += (size_t)r;
    got[n] = 0;
    close(c);
    printf("connect %s:%s -> %s\n", host, port, got);
    fflush(stdout);
    return strcmp(got, "standin:ping") == 0 ? 0 : 1;
}

static int serve(const char *port) {
    struct sockaddr_in sa;
    struct pollfd p;
    char got[64];
    char out[80];
    ssize_t r;
    int one = 1;
    int s;
    int c;
    if (addr(&sa, "127.0.0.1", port) != 0)
        return 1;
    s = socket(AF_INET, SOCK_STREAM, 0);
    if (s < 0)
        return fail("socket");
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (bind(s, (struct sockaddr *)&sa, sizeof(sa)) != 0)
        return fail("bind");
    if (listen(s, 4) != 0)
        return fail("listen");
    printf("listen 127.0.0.1:%s\n", port);
    fflush(stdout);
    p.fd = s;
    p.events = POLLIN;
    if (poll(&p, 1, 30000) != 1) {
        fprintf(stderr, "payload: no inbound connection in 30 s\n");
        return 2;
    }
    c = accept(s, NULL, NULL);
    if (c < 0)
        return fail("accept");
    r = read(c, got, sizeof(got) - 1);
    if (r < 0)
        return fail("read");
    got[r] = 0;
    snprintf(out, sizeof(out), "inbound:%s", got);
    if (write(c, out, strlen(out)) < 0)
        return fail("write");
    close(c);
    close(s);
    printf("accept -> %s\n", got);
    fflush(stdout);
    return 0;
}

int main(int argc, char **argv) {
    int r;
    if (argc != 4 && argc != 5) {
        fprintf(stderr, "usage: payload HOST PORT CODE [LISTEN]\n");
        return 64;
    }
    r = ask(argv[1], argv[2]);
    if (r != 0)
        return r;
    if (argc == 5) {
        r = serve(argv[4]);
        if (r != 0)
            return r;
    }
    return atoi(argv[3]);
}
