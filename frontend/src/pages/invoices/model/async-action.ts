export async function runAsyncAction<T>(
  work: () => Promise<T>,
  onError?: (error: unknown) => void | Promise<void>,
  onFinally?: () => void,
): Promise<T | undefined> {
  try {
    return await work();
  } catch (error) {
    await onError?.(error);
    return undefined;
  } finally {
    onFinally?.();
  }
}

export function runSequentially<T>(
  items: readonly T[],
  step: (item: T) => Promise<boolean | void>,
): Promise<void> {
  return items
    .reduce<Promise<boolean>>(
      (chain, item) =>
        chain.then(async (keepGoing) => {
          if (!keepGoing) return false;
          const result = await step(item);
          return result !== false;
        }),
      Promise.resolve(true),
    )
    .then(() => undefined);
}
