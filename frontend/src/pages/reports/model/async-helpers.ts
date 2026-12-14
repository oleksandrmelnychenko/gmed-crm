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
