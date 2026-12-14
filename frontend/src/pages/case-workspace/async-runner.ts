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
  onError: (error: unknown) => T | Promise<T>,
  onFinally?: () => void,
): Promise<T> {
  try {
    return await task();
  } catch (error) {
    return await onError(error);
  } finally {
    onFinally?.();
  }
}

export function throwError(error: unknown): never {
  if (typeof error === "string") throw new Error(error);
  throw error;
}
