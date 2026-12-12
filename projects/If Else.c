#include <stdio.h>

int main(){
    int a, b;
    
    printf("Enter first value : \n");
    scanf("%d", &a);
    printf("Enter second value : \n");
    scanf("%d", &b);
    
    if (a > b) {
        printf("%d is bigger than %d",a,b);
    } else {
        printf("%d is bigger than %d",b,a);
    }
}