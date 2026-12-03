#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "libhash.h"

static void *worker(void *arg) {
    (void)arg;
    const char *s = "from a thread";
    printf("thread hash %llu calls %d\n", (unsigned long long)pikoc_hash((uint8_t *)s, strlen(s)), pikoc_calls());
    return NULL;
}

int main(void) {
    const char *s = "hello";
    printf("hash %llu\n", (unsigned long long)pikoc_hash((uint8_t *)s, strlen(s)));
    int32_t xs[] = {1, 2, 3, 4};
    Stats st;
    bool ok = pikoc_stats(xs, 4, &st);
    printf("stats %d %llu %llu calls %d\n", ok, (unsigned long long)st.count, (unsigned long long)st.sum, pikoc_calls());
    pthread_t t;
    pthread_create(&t, NULL, worker, NULL);
    pthread_join(t, NULL);
    printf("main calls %d\n", pikoc_calls());
    Stats sc = pikoc_scale(st, 3);
    printf("scaled %llu %llu\n", (unsigned long long)sc.count, (unsigned long long)sc.sum);
    char *g = pikoc_greet("Zoë");
    printf("%s\n", g);
    free(g);
    return 0;
}
