/**
 * Does one piece of work at a time. What arrives meanwhile replaces what
 * waits, so a fast pointer never fills a queue, but every piece of work that
 * was started is finished and can be shown.
 */
export class Latest<T> {
  private waiting: { value: T } | null = null;
  private running = false;

  constructor(private readonly work: (value: T) => Promise<void>) {}

  push(value: T): void {
    this.waiting = { value };
    if (!this.running) void this.run();
  }

  private async run(): Promise<void> {
    this.running = true;
    try {
      while (this.waiting) {
        const { value } = this.waiting;
        this.waiting = null;
        await this.work(value);
      }
    } finally {
      this.running = false;
    }
  }
}
