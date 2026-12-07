/* Output of SDCC's regression framework (fwk/lib/testfwk.c) for cpic.

   The framework prints through _putchar.  Here the characters go into a RAM
   buffer that tools/sdcc-regress reads from the simulator after the program
   has stopped (main returns: the simulator halts), so no UART is needed.

     mailbox           text, kept NUL-terminated after every character
     mailbox_ovf       1 when a character did not fit
     mailbox_tail      ring of the characters written after an overflow
     mailbox_tail_pos  next write position in the ring

   After an overflow the ring keeps the end of the output, so the final
   "--- Summary" line, the only one the counts come from, survives.

   The generated suites print "Running <test>" for every test function.
   Nothing reads those lines ("--- Running:", "--- FAIL" and "--- Summary"
   are what count), so they are dropped to leave the buffer for failure
   messages: the first characters of each line are held back while they
   match "Running ". */

#ifndef MAILBOX_SIZE
#define MAILBOX_SIZE 512
#endif
#define TAIL_SIZE 64           /* a power of two */

/* volatile: the simulator reads them after the run, and nothing in the
   program does, so without it the stores could be removed. */
volatile char mailbox[MAILBOX_SIZE];
volatile unsigned char mailbox_ovf;
volatile char mailbox_tail[TAIL_SIZE];
volatile unsigned char mailbox_tail_pos;

static unsigned int mailbox_idx;

static const char skip_prefix[] = "Running ";
#define SKIP_LEN 8
static unsigned char prefix_pos;  /* prefix characters held back; 0xff: line is kept */
static unsigned char skipping;    /* dropping the rest of a "Running " line */

static void
store (char c)
{
  if (mailbox_idx < MAILBOX_SIZE - 1)
    {
      mailbox[mailbox_idx++] = c;
      mailbox[mailbox_idx] = '\0';
    }
  else
    {
      mailbox_ovf = 1;
      mailbox_tail[mailbox_tail_pos] = c;
      mailbox_tail_pos = (mailbox_tail_pos + 1) & (TAIL_SIZE - 1);
    }
}

void
_putchar (char c)
{
  unsigned char i;

  if (skipping)
    {
      if (c == '\n')
        {
          skipping = 0;
          prefix_pos = 0;
        }
      return;
    }
  if (prefix_pos != 0xff)
    {
      if (c == skip_prefix[prefix_pos])
        {
          if (++prefix_pos == SKIP_LEN)
            skipping = 1;
          return;
        }
      for (i = 0; i < prefix_pos; i++)   /* not a "Running " line: release */
        store (skip_prefix[i]);
      prefix_pos = 0xff;
    }
  store (c);
  if (c == '\n')
    prefix_pos = 0;
}

void
_initEmu (void)
{
  unsigned char i;

  mailbox_idx = 0;
  mailbox[0] = '\0';
  mailbox_ovf = 0;
  for (i = 0; i < TAIL_SIZE; i++)
    mailbox_tail[i] = '\0';
  mailbox_tail_pos = 0;
  prefix_pos = 0;
  skipping = 0;
}

/* cpic's printf, putchar and puts write through putch, which the program
   defines (docs/manual/library.md 9.6.1).  What the tests print themselves
   is not checked (only their ASSERTs are), so it is dropped rather than
   taking mailbox space from the failure messages. */
void
putch (char c)
{
  (void) c;
}

void
_exitEmu (void)
{
  /* Returning to main, which returns: the simulator stops at the halt. */
}
