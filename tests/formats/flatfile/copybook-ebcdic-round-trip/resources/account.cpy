      * Account records, as a COBOL program would declare them.
       01  ACCOUNT.
           05  ACCT-ID      PIC 9(4).
           05  NAME         PIC X(6).
           05  BALANCE      PIC S9(5)V99 COMP-3.
           05  FLAGS        PIC S9(4) COMP.
           05  DELTA        PIC S9(3).
           05  N-ITEMS      PIC 9.
           05  ITEMS OCCURS 0 TO 3 TIMES DEPENDING ON N-ITEMS.
               10  CODE     PIC XX.
               10  FILLER   PIC X.
