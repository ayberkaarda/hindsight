HINDSIGHT, a time-travel debugger for WebAssembly programs
https://github.com/ayberkaarda/hindsight

Find the cause of a crash in the example, from this folder. The commands are
the same in PowerShell and on Linux. The older Windows command prompt needs
hindsight without ./ in front:

  ./hindsight record example/ledger.wasm
  ./hindsight serve ledger.hsr --source example

Open the printed address in a browser. The program crashed in the function
largest_gap, because account->next is no address any more. Open "account"
under Variables and ask "Who wrote this?" next to "next".

The same on the command line:

  ./hindsight state ledger.hsr --variables
  ./hindsight find ledger.hsr --variable "account->next"

A recording contains everything the program read, also secrets. Look at it like
that before you share it. This is a debugger, not a sandbox for hostile
programs in production.

Hindsight has the licence in LICENSE. The software of other authors in it is
listed in THIRD-PARTY-NOTICES.txt.
