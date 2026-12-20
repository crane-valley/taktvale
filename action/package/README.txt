Taktvale action sample

Extract the entire archive to a new folder you can write to.
From the extracted taktvale folder, use these commands offline.

Windows x64 (PowerShell)
  .\taktvale.exe run --sample
  .\taktvale.exe inspect 3 --sample

Linux x64 (Ubuntu 24.04 with glibc and libgcc_s)
  ./taktvale run --sample
  ./taktvale inspect 3 --sample

The first command prints six ticks of Crossfire as JSON. The second
prints the single frame for tick 3. Both exit with status 0.
The built-in encounter needs no setup, source tree or network.
To remove this sample, delete the extracted folder.

This is a development build for local testing. See build.json, LICENSE,
NOTICE and licenses/ for its identity and third-party notices.
