export async function runWithFinally<T>(
  task: () => Promise<T>,
  onFinally: () => void,
): Promise<T> {
  try {
    return await task();
  } finally {
    onFinally();
  }
}

export async function runWithErrorHandling<T>(
  task: () => Promise<T>,
  onError: (error: unknown) => void,
  onFinally?: () => void,
  rethrow = false,
): Promise<T | undefined> {
  try {
    return await task();
  } catch (error) {
    onError(error);
    if (rethrow) {
      throw error;
    }
    return undefined;
  } finally {
    onFinally?.();
  }
}
