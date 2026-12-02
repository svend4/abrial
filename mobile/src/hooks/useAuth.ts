import { useSelector, useDispatch } from 'react-redux';
import { useEffect, useState } from 'react';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { RootState, AppDispatch } from '@redux/store';
import { restoreToken, loginSuccess } from '@redux/slices/authSlice';

/**
 * Custom hook for authentication
 * Handles token restoration from AsyncStorage on app load
 */
export function useAuth() {
  const dispatch = useDispatch<AppDispatch>();
  const auth = useSelector((state: RootState) => state.auth);
  const [isLoading, setIsLoading] = useState(true);

  useEffect(() => {
    const restoreTokenAsync = async () => {
      try {
        const token = await AsyncStorage.getItem('authToken');
        const userStr = await AsyncStorage.getItem('authUser');

        if (token && userStr) {
          const user = JSON.parse(userStr);
          dispatch(restoreToken({ user, token }));
        }
      } catch (e) {
        console.error('Failed to restore token', e);
      } finally {
        setIsLoading(false);
      }
    };

    restoreTokenAsync();
  }, [dispatch]);

  return {
    ...auth,
    isLoading,
  };
}
