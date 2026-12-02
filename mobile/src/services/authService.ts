import AsyncStorage from '@react-native-async-storage/async-storage';
import * as SecureStore from 'expo-secure-store';
import * as LocalAuthentication from 'expo-local-authentication';
import apiClient from './apiClient';
import { User } from '@redux/slices/authSlice';

/**
 * Authentication service
 * Handles login, logout, token management, and biometric authentication
 */
class AuthService {
  /**
   * Login with email and password
   */
  async login(email: string, password: string): Promise<{ user: User; token: string }> {
    try {
      const response = await apiClient.login(email, password);
      const { token, user } = response.data;

      // Store token securely
      await SecureStore.setItemAsync('authToken', token);
      await AsyncStorage.setItem('authToken', token);
      await AsyncStorage.setItem('authUser', JSON.stringify(user));

      return { user, token };
    } catch (error: any) {
      const message = error.response?.data?.error || 'Login failed';
      throw new Error(message);
    }
  }

  /**
   * Logout
   */
  async logout(): Promise<void> {
    try {
      await apiClient.logout();
    } catch (error) {
      console.error('Logout API error', error);
    } finally {
      // Clear stored credentials
      await SecureStore.deleteItemAsync('authToken');
      await AsyncStorage.removeItem('authToken');
      await AsyncStorage.removeItem('authUser');
      await AsyncStorage.removeItem('biometricEnabled');
    }
  }

  /**
   * Check biometric availability
   */
  async isBiometricAvailable(): Promise<boolean> {
    try {
      const compatible = await LocalAuthentication.hasHardwareAsync();
      const enrolled = await LocalAuthentication.isEnrolledAsync();
      return compatible && enrolled;
    } catch (error) {
      console.error('Biometric check error', error);
      return false;
    }
  }

  /**
   * Get available biometric types
   */
  async getAvailableBiometrics(): Promise<string[]> {
    try {
      return await LocalAuthentication.supportedAuthenticationTypesAsync();
    } catch (error) {
      console.error('Get biometric types error', error);
      return [];
    }
  }

  /**
   * Authenticate with biometrics
   */
  async authenticateWithBiometrics(reason: string = 'Authenticate to unlock Abrial'): Promise<boolean> {
    try {
      const result = await LocalAuthentication.authenticateAsync({
        disableDeviceFallback: false,
        reason,
      });
      return result.success;
    } catch (error) {
      console.error('Biometric authentication error', error);
      return false;
    }
  }

  /**
   * Enable biometric authentication (store email securely)
   */
  async enableBiometric(email: string): Promise<void> {
    try {
      const isAvailable = await this.isBiometricAvailable();
      if (!isAvailable) {
        throw new Error('Biometric not available on this device');
      }

      // Authenticate first
      const authenticated = await this.authenticateWithBiometrics(
        'Enable biometric authentication for Abrial'
      );
      if (!authenticated) {
        throw new Error('Biometric authentication failed');
      }

      // Store email securely
      await SecureStore.setItemAsync('biometricEmail', email);
      await AsyncStorage.setItem('biometricEnabled', 'true');
    } catch (error: any) {
      throw new Error(error.message || 'Failed to enable biometric');
    }
  }

  /**
   * Disable biometric authentication
   */
  async disableBiometric(): Promise<void> {
    try {
      await SecureStore.deleteItemAsync('biometricEmail');
      await AsyncStorage.removeItem('biometricEnabled');
    } catch (error) {
      console.error('Failed to disable biometric', error);
    }
  }

  /**
   * Check if biometric is enabled
   */
  async isBiometricEnabled(): Promise<boolean> {
    try {
      const enabled = await AsyncStorage.getItem('biometricEnabled');
      return enabled === 'true';
    } catch (error) {
      return false;
    }
  }

  /**
   * Get biometric email
   */
  async getBiometricEmail(): Promise<string | null> {
    try {
      return await SecureStore.getItemAsync('biometricEmail');
    } catch (error) {
      return null;
    }
  }

  /**
   * Login with biometric
   */
  async loginWithBiometric(password: string): Promise<{ user: User; token: string } | null> {
    try {
      const authenticated = await this.authenticateWithBiometrics();
      if (!authenticated) {
        return null;
      }

      const email = await this.getBiometricEmail();
      if (!email) {
        throw new Error('No email found for biometric login');
      }

      return await this.login(email, password);
    } catch (error: any) {
      throw new Error(error.message || 'Biometric login failed');
    }
  }

  /**
   * Restore session from stored token
   */
  async restoreSession(): Promise<{ user: User; token: string } | null> {
    try {
      const token = await AsyncStorage.getItem('authToken');
      const userStr = await AsyncStorage.getItem('authUser');

      if (token && userStr) {
        const user = JSON.parse(userStr);
        return { user, token };
      }

      return null;
    } catch (error) {
      console.error('Failed to restore session', error);
      return null;
    }
  }

  /**
   * Validate token
   */
  async validateToken(token: string): Promise<boolean> {
    try {
      // Try to make an authenticated request
      const response = await apiClient.healthCheck();
      return response.status === 200;
    } catch (error) {
      return false;
    }
  }
}

export default new AuthService();
