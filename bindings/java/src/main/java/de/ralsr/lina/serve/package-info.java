/**
 * A pure-Java client of {@code lina serve}, the out-of-process worker.
 *
 * <p>{@link de.ralsr.lina.serve.LinaServeClient} drives one worker process over
 * its standard input and output; {@link de.ralsr.lina.serve.LinaServePool} shares
 * several among threads and replaces workers that die or hang. Nothing in
 * this package loads the native library: it needs only the {@code lina}
 * executable. The protocol is described in {@code docs/serve.md}.
 */
package de.ralsr.lina.serve;
