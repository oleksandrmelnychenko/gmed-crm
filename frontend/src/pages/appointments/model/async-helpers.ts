export async function runWithFinally<T>(
  work: () => Promise<T>,
  onFinally: () => void,
): Promise<T> {
  try {
    return await work();
  } finally {
    onFinally();
  }
}

export async function runWithErrorHandling<T>(
  work: () => Promise<T>,
  onError: (error: unknown) => void,
  onFinally?: () => void,
): Promise<T | undefined> {
  try {
    return await work();
  } catch (error) {
    onError(error);
    return undefined;
  } finally {
    onFinally?.();
  }
}
