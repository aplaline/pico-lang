#include <stdint.h>
#include <stdlib.h>

/* Bit-fields (#75), at the target's offsets. */
struct Flags {
  unsigned int ready : 1;
  unsigned int mode : 3;
  int level : 4;
  unsigned char tag;
  unsigned short wide : 12;
  long long big;
  unsigned int : 0;
  unsigned int last : 7;
};

/* Function-like macros: integer arithmetic becomes functions (#75); the rest is left out. */
#define MAKE_VERSION(major, minor) (((major) << 16) | (minor))
#define TIMES3(x) ((x) * 3 + 0x0)
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define CALLS(x) foo(x)
