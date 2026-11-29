/* Switchyard delivery-spike placeholder. Not the real app.
 * Prints its version and exits 0. With `--marker PATH` it also writes a line
 * to PATH, so a launch through Launch Services (`open`) can be asserted
 * headlessly. */
#include <stdio.h>
#include <string.h>

#ifndef APP_VERSION
#define APP_VERSION "0.0.0"
#endif

int main(int argc, char **argv) {
  const char *marker = NULL;
  for (int i = 1; i < argc; i++) {
    if (strcmp(argv[i], "--marker") == 0 && i + 1 < argc) {
      marker = argv[++i];
    }
  }
  printf("switchyard-placeholder %s\n", APP_VERSION);
  if (marker != NULL) {
    FILE *f = fopen(marker, "w");
    if (f == NULL) {
      perror("marker");
      return 2;
    }
    fprintf(f, "launched %s\n", APP_VERSION);
    fclose(f);
  }
  return 0;
}
