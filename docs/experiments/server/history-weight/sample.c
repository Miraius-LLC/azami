#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static void *capture(void *unused) {
    if (unused) return NULL;
    for (;;) {
        if (unlink("allocator.request") == 0) {
            FILE *output = fopen("allocator.tmp", "w");
            if (!output) return NULL;
            malloc_info(0, output);
            if (fclose(output) != 0) return NULL;
            if (rename("allocator.tmp", "allocator.xml") != 0) return NULL;
        }
        usleep(25000);
    }
}

__attribute__((constructor)) static void start_capture(void) {
    if (!getenv("AZAMI_HISTORY_ALLOCATOR_PROBE")) return;
    pthread_t thread;
    if (pthread_create(&thread, NULL, capture, NULL) == 0)
        pthread_detach(thread);
}
