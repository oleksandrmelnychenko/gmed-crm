export async function runAsyncAction<T>(
  work: () => Promise<T>,
  onError?: (error: unknown) => void,
  onFinally?: () => void,
): Promise<T | undefined> {
  try {
    return await work();
  } catch (error) {
    onError?.(error);
    return undefined;
  } finally {
    onFinally?.();
  }
}
